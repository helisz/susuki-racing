use super::*;
use wasm_bindgen::prelude::*;
use winit::platform::web::{EventLoopExtWebSys, WindowAttributesExtWebSys};

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_name = rainstrikeReady)]
    pub fn ready();
    #[wasm_bindgen(js_name = rainstrikePause)]
    pub fn pause(value: bool);
}

pub type Pending = std::rc::Rc<std::cell::RefCell<Option<Display>>>;

pub fn start(app: &App, el: &ActiveEventLoop) {
    let canvas = web_sys::window()
        .unwrap()
        .document()
        .unwrap()
        .get_element_by_id("game")
        .unwrap()
        .dyn_into()
        .unwrap();
    let window = Arc::new(
        el.create_window(Window::default_attributes().with_canvas(Some(canvas)))
            .unwrap(),
    );
    let assets = app.assets.clone();
    let pending = app.pending.clone();
    wasm_bindgen_futures::spawn_local(async move {
        let display = Display::init(window.clone(), &assets).await;
        *pending.borrow_mut() = Some(display);
        window.request_redraw();
    });
}

pub fn run() {
    console_error_panic_hook::set_once();
    susuki::files::mount(include_bytes!("../../target/rainstrike.pack")).unwrap();
    let assets = assets::load(std::path::Path::new("art"), None).unwrap();
    let g = Game::new(&assets);
    EventLoop::new().unwrap().spawn_app(App::new(assets, g));
}
