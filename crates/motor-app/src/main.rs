//! Motor viewer. WASD to move, E/Q up and down, Shift to go faster,
//! hold the right mouse button to look around, Esc to quit.
//! 1 and 2 lower and raise the exposure, B switches the bloom on and off.

use std::sync::Arc;
use std::time::Instant;

use glam::Vec3;
use motor_core::{demo_city, perspective_webgpu, Clock, FlyCamera, FrameView, Scene};
use motor_gpu::PostSettings;
use motor_runtime::GpuSession;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{DeviceEvent, DeviceId, ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{CursorGrabMode, Window, WindowId};

const FOV_Y: f32 = 60.0;
const NEAR: f32 = 0.1;
const FAR: f32 = 600.0;
const WALK_SPEED: f32 = 14.0;
const RUN_SPEED: f32 = 48.0;
const LOOK_RADIANS_PER_COUNT: f32 = 0.0022;
/// One press of 1 or 2 changes the exposure by a quarter of a photographic stop.
const EXPOSURE_STEP: f32 = 1.189_207_1;

#[derive(Default)]
struct Keys {
    forward: bool,
    back: bool,
    left: bool,
    right: bool,
    up: bool,
    down: bool,
    fast: bool,
}

impl Keys {
    /// Returns false for keys the viewer does not use.
    fn set(&mut self, code: KeyCode, down: bool) -> bool {
        let slot = match code {
            KeyCode::KeyW | KeyCode::ArrowUp => &mut self.forward,
            KeyCode::KeyS | KeyCode::ArrowDown => &mut self.back,
            KeyCode::KeyA | KeyCode::ArrowLeft => &mut self.left,
            KeyCode::KeyD | KeyCode::ArrowRight => &mut self.right,
            KeyCode::KeyE | KeyCode::Space => &mut self.up,
            KeyCode::KeyQ | KeyCode::ControlLeft => &mut self.down,
            KeyCode::ShiftLeft | KeyCode::ShiftRight => &mut self.fast,
            _ => return false,
        };
        *slot = down;
        true
    }

    /// Local wish direction: x right, y up, z forward.
    fn wish(&self) -> Vec3 {
        let axis = |plus: bool, minus: bool| plus as i32 as f32 - minus as i32 as f32;
        Vec3::new(
            axis(self.right, self.left),
            axis(self.up, self.down),
            axis(self.forward, self.back),
        )
    }
}

/// Average frame time, shown in the window title twice a second.
struct FrameMeter {
    since: Instant,
    frames: u32,
}

impl FrameMeter {
    fn new() -> Self {
        Self {
            since: Instant::now(),
            frames: 0,
        }
    }

    fn tick(&mut self) -> Option<f32> {
        self.frames += 1;
        let elapsed = self.since.elapsed().as_secs_f32();
        if elapsed < 0.5 {
            return None;
        }
        let ms = elapsed * 1000.0 / self.frames as f32;
        self.since = Instant::now();
        self.frames = 0;
        Some(ms)
    }
}

struct App {
    scene: Scene,
    session: Option<GpuSession>,
    camera: FlyCamera,
    clock: Clock,
    keys: Keys,
    looking: bool,
    meter: FrameMeter,
}

impl App {
    fn new() -> Self {
        Self {
            scene: demo_city(),
            session: None,
            camera: FlyCamera::looking_at(Vec3::new(46.0, 20.0, 54.0), Vec3::new(0.0, 5.0, 0.0)),
            clock: Clock::new(),
            keys: Keys::default(),
            looking: false,
            meter: FrameMeter::new(),
        }
    }

    fn set_looking(&mut self, looking: bool) {
        let Some(session) = &self.session else { return };
        let window = session.window();
        if looking {
            // Locked keeps the pointer in place (Wayland, macOS). X11 only has Confined.
            let grabbed = window
                .set_cursor_grab(CursorGrabMode::Locked)
                .or_else(|_| window.set_cursor_grab(CursorGrabMode::Confined));
            if let Err(error) = grabbed {
                log::warn!("cannot grab the pointer: {error}");
            }
        } else if let Err(error) = window.set_cursor_grab(CursorGrabMode::None) {
            log::warn!("cannot release the pointer: {error}");
        }
        window.set_cursor_visible(!looking);
        self.looking = looking;
    }

    /// Keys that change the look of the image. Called on press, not on repeat.
    fn adjust_post(&mut self, code: KeyCode) {
        let Some(session) = &mut self.session else {
            return;
        };
        let post = session.post_mut();
        match code {
            KeyCode::Digit1 => post.exposure = (post.exposure / EXPOSURE_STEP).max(0.05),
            KeyCode::Digit2 => post.exposure = (post.exposure * EXPOSURE_STEP).min(8.0),
            KeyCode::KeyB if post.bloom > 0.0 => post.bloom = 0.0,
            KeyCode::KeyB => post.bloom = PostSettings::default().bloom,
            _ => return,
        }
        log::info!("exposure {:.2}, bloom {:.2}", post.exposure, post.bloom);
    }

    fn frame(&mut self, event_loop: &ActiveEventLoop) {
        let Some(session) = &mut self.session else {
            return;
        };
        let dt = self.clock.tick();
        let speed = if self.keys.fast {
            RUN_SPEED
        } else {
            WALK_SPEED
        };
        self.camera.fly(self.keys.wish(), speed, dt);

        let size = session.window().inner_size();
        let aspect = size.width.max(1) as f32 / size.height.max(1) as f32;
        let frame = FrameView {
            view: self.camera.view(),
            proj: perspective_webgpu(FOV_Y.to_radians(), aspect, NEAR, FAR),
            eye: self.camera.position,
            time: self.clock.time(),
            dt,
        };
        if let Err(error) = session.render(&frame) {
            log::error!("render: {error:#}");
            event_loop.exit();
            return;
        }
        if let Some(ms) = self.meter.tick() {
            log::debug!("{ms:.2} ms per frame");
            session.window().set_title(&format!(
                "Motor · {} instancias · {} partículas · {ms:.2} ms · {:.0} fps",
                session.instance_count(),
                session.particle_count(),
                1000.0 / ms
            ));
        }
        session.window().request_redraw();
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.session.is_some() {
            return;
        }
        let attributes = Window::default_attributes()
            .with_title("Motor")
            .with_inner_size(LogicalSize::new(1280.0, 720.0));
        let opened = event_loop
            .create_window(attributes)
            .map_err(anyhow::Error::from)
            .and_then(|window| {
                pollster::block_on(GpuSession::open(
                    event_loop.owned_display_handle(),
                    Arc::new(window),
                    &self.scene,
                ))
            });
        match opened {
            Ok(session) => {
                session.window().request_redraw();
                self.session = Some(session);
            }
            Err(error) => {
                log::error!("cannot start: {error:#}");
                event_loop.exit();
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                if let Some(session) = &mut self.session {
                    session.resize(size.width, size.height);
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                let PhysicalKey::Code(code) = event.physical_key else {
                    return;
                };
                let down = event.state == ElementState::Pressed;
                if code == KeyCode::Escape && down {
                    event_loop.exit();
                } else if !self.keys.set(code, down) && down && !event.repeat {
                    self.adjust_post(code);
                }
            }
            WindowEvent::MouseInput {
                button: MouseButton::Right,
                state,
                ..
            } => self.set_looking(state == ElementState::Pressed),
            // Key releases are not delivered to an unfocused window.
            WindowEvent::Focused(false) => {
                self.keys = Keys::default();
                self.set_looking(false);
            }
            WindowEvent::RedrawRequested => self.frame(event_loop),
            _ => {}
        }
    }

    fn device_event(&mut self, _: &ActiveEventLoop, _: DeviceId, event: DeviceEvent) {
        if let DeviceEvent::MouseMotion { delta: (dx, dy) } = event {
            if self.looking {
                self.camera.look(
                    dx as f32 * LOOK_RADIANS_PER_COUNT,
                    -dy as f32 * LOOK_RADIANS_PER_COUNT,
                );
            }
        }
    }
}

fn main() -> anyhow::Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    let event_loop = EventLoop::new()?;
    event_loop.set_control_flow(ControlFlow::Poll);
    event_loop.run_app(&mut App::new())?;
    Ok(())
}
