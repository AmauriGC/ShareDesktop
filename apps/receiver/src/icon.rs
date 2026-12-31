use winit::window::{Icon, WindowAttributes};

const PNG: &[u8] = include_bytes!("../../desktop/icons/icon.png");
/// El `.desktop` instalado. Con Wayland, el icono de la ventana sale de ahí.
#[cfg(target_os = "linux")]
const APPLICATION: &str = "sharedesktop";

/// Pone el icono de ShareDesktop. Sin él, la ventana funciona igual.
pub fn apply(attributes: WindowAttributes) -> WindowAttributes {
    let icon = load();
    #[cfg(windows)]
    let attributes = {
        use winit::platform::windows::WindowAttributesExtWindows;
        attributes.with_taskbar_icon(icon.clone())
    };
    // El nombre es el mismo dato para Wayland y para X11.
    #[cfg(target_os = "linux")]
    let attributes = {
        use winit::platform::wayland::WindowAttributesExtWayland;
        attributes.with_name(APPLICATION, APPLICATION)
    };
    attributes.with_window_icon(icon)
}

fn load() -> Option<Icon> {
    let mut reader = png::Decoder::new(std::io::Cursor::new(PNG))
        .read_info()
        .ok()?;
    let mut pixels = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut pixels).ok()?;
    pixels.truncate(info.buffer_size());
    // Si no fuera RGBA de 8 bits, el tamaño no cuadra y no hay icono.
    Icon::from_rgba(pixels, info.width, info.height).ok()
}

#[cfg(test)]
mod tests {
    #[test]
    fn el_icono_se_puede_usar() {
        assert!(super::load().is_some());
    }
}
