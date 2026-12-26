use emulator::gpu::{Display, SCREEN_HEIGHT, SCREEN_WIDTH};
use glow::{HasContext, NativeProgram, NativeVertexArray};
use sdl2::video::{GLContext, GLProfile, SwapInterval, Window};

const PALETTE: [[f32; 3]; 4] = [[1.0; 3], [0.67; 3], [0.33; 3], [0.0; 3]];
const GHOSTING: f32 = 0.3;
const GRID: f32 = 0.2;

pub struct GlDisplay {
    gl: glow::Context,
    _gl_context: GLContext, // must stay alive, dropping it deletes the context
    window: Window,
    frame_texture: glow::Texture,
    prev_frame_texture: glow::Texture,
    program: NativeProgram,
    vao: NativeVertexArray,
}

impl GlDisplay {
    pub fn new(sdl: &sdl2::Sdl) -> Self {
        let video_subsystem = sdl.video().unwrap();

        // Must be set before the window is created
        let gl_attr = video_subsystem.gl_attr();
        gl_attr.set_context_profile(GLProfile::Core);
        gl_attr.set_context_version(3, 3);

        let window = video_subsystem
            .window("rust gameboy emulator", 1000, 800)
            .position_centered()
            .resizable()
            .opengl()
            .build()
            .unwrap();

        let gl_context = window.gl_create_context().unwrap();
        // VSync is optional, so ignore errors
        let _ = video_subsystem.gl_set_swap_interval(SwapInterval::VSync);

        let gl = unsafe {
            glow::Context::from_loader_function(|name| {
                video_subsystem.gl_get_proc_address(name) as *const _
            })
        };

        let frame_texture = create_frame_texture(&gl);
        let prev_frame_texture = create_frame_texture(&gl);
        let program = create_program(&gl);
        let vao = unsafe { gl.create_vertex_array().unwrap() };
        set_uniforms(&gl, program);

        GlDisplay {
            gl,
            _gl_context: gl_context,
            window,
            frame_texture,
            prev_frame_texture,
            program,
            vao,
        }
    }

    pub fn draw(&mut self) {
        let (width, height) = self.window.drawable_size();
        unsafe {
            let (width, height) = (width as i32, height as i32);
            let scale =
                (width as f32 / SCREEN_WIDTH as f32).min(height as f32 / SCREEN_HEIGHT as f32);
            let w = (SCREEN_WIDTH as f32 * scale).round() as i32;
            let h = (SCREEN_HEIGHT as f32 * scale).round() as i32;
            self.gl.viewport((width - w) / 2, (height - h) / 2, w, h);
            self.gl.clear_color(0.2, 0.4, 0.2, 1.0);
            self.gl.clear(glow::COLOR_BUFFER_BIT);
            self.gl.use_program(Some(self.program));
            self.gl.bind_vertex_array(Some(self.vao));
            self.gl.active_texture(glow::TEXTURE0);
            self.gl
                .bind_texture(glow::TEXTURE_2D, Some(self.frame_texture));
            self.gl.active_texture(glow::TEXTURE1);
            self.gl
                .bind_texture(glow::TEXTURE_2D, Some(self.prev_frame_texture));
            self.gl.draw_arrays(glow::TRIANGLES, 0, 3);
        }
        self.window.gl_swap_window();
    }
}

impl Display for GlDisplay {
    fn present(&mut self, frame_buffer: &[emulator::gpu::DmgColor; emulator::gpu::SCREEN_PIXELS]) {
        std::mem::swap(&mut self.frame_texture, &mut self.prev_frame_texture);
        unsafe {
            self.gl
                .bind_texture(glow::TEXTURE_2D, Some(self.frame_texture));
            self.gl.tex_sub_image_2d(
                glow::TEXTURE_2D,
                0,
                0,
                0,
                SCREEN_WIDTH as i32,
                SCREEN_HEIGHT as i32,
                glow::RED_INTEGER,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(Some(bytemuck::cast_slice(frame_buffer))),
            );
        }

        self.draw();
    }
}

fn create_frame_texture(gl: &glow::Context) -> glow::Texture {
    unsafe {
        let texture = gl.create_texture().unwrap();
        gl.bind_texture(glow::TEXTURE_2D, Some(texture));

        // Integer textures only support NEAREST
        for (name, value) in [
            (glow::TEXTURE_MIN_FILTER, glow::NEAREST),
            (glow::TEXTURE_MAG_FILTER, glow::NEAREST),
            (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
            (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
        ] {
            gl.tex_parameter_i32(glow::TEXTURE_2D, name, value as i32);
        }

        gl.tex_image_2d(
            glow::TEXTURE_2D,
            0,
            glow::R8UI as i32, // format on the GPU
            SCREEN_WIDTH as i32,
            emulator::gpu::SCREEN_HEIGHT as i32,
            0,
            glow::RED_INTEGER, // format of our data
            glow::UNSIGNED_BYTE,
            glow::PixelUnpackData::Slice(Some(&[0; emulator::gpu::SCREEN_PIXELS])),
        );
        texture
    }
}

fn create_program(gl: &glow::Context) -> glow::Program {
    let sources = [
        (glow::VERTEX_SHADER, include_str!("shaders/frame.vert")),
        (glow::FRAGMENT_SHADER, include_str!("shaders/frame.frag")),
    ];

    unsafe {
        let program = gl.create_program().unwrap();

        for (kind, source) in sources {
            let shader = gl.create_shader(kind).unwrap();
            gl.shader_source(shader, source);
            gl.compile_shader(shader);
            assert!(
                gl.get_shader_compile_status(shader),
                "{}",
                gl.get_shader_info_log(shader)
            );
            gl.attach_shader(program, shader);
            gl.delete_shader(shader); // freed together with the program
        }

        gl.link_program(program);
        assert!(
            gl.get_program_link_status(program),
            "{}",
            gl.get_program_info_log(program)
        );
        program
    }
}

fn set_uniforms(gl: &glow::Context, program: glow::Program) {
    unsafe {
        let location = |name| gl.get_uniform_location(program, name);

        gl.use_program(Some(program)); // uniforms apply to the active program
        gl.uniform_1_i32(location("frame").as_ref(), 0); // TEXTURE0
        gl.uniform_1_i32(location("prev_frame").as_ref(), 1); // TEXTURE1
        gl.uniform_3_f32_slice(location("palette").as_ref(), PALETTE.as_flattened());
        gl.uniform_1_f32(location("ghosting").as_ref(), GHOSTING);
        gl.uniform_1_f32(location("grid").as_ref(), GRID);
    }
}
