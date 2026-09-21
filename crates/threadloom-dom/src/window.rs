use wasm_bindgen::prelude::*;

/// Minimizes the application window.
pub fn minimize() {
    send_window_action("minimize");
}

/// Maximizes the application window.
pub fn maximize() {
    send_window_action("maximize");
}

/// Toggles between maximized and restored window states.
pub fn toggle_maximize() {
    send_window_action("toggle_maximize");
}

/// Closes the application window.
pub fn close() {
    send_window_action("close");
}

/// Initiates dragging of the application window via native window manager.
pub fn drag() {
    send_window_action("drag");
}

fn send_window_action(action: &str) {
    if let Some(win) = web_sys::window() {
        let js = format!(
            r#"if (window.ipc && window.ipc.postMessage) {{
                window.ipc.postMessage(JSON.stringify({{ type: "threadloom:window", action: "{}" }}));
            }} else {{
                console.log("[Threadloom Window]", "{}");
            }}"#,
            action, action
        );
        let _ = js_sys::eval(&js);
    }
}
