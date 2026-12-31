use std::{
    error::Error,
    ptr,
    time::{Duration, Instant},
};

use sharedesktop_platform_windows::HardwareEncoder;
use sharedesktop_video::{
    Content, Decoder, Encoded, Encoder, EncoderSettings, I420Frame, KEYFRAME_INTERVAL,
    OpenH264Decoder, OpenH264Encoder,
    color::{BgraView, bgra_to_i420},
};
use windows::{
    Win32::{
        Foundation::{COLORREF, FILETIME, RECT},
        Graphics::Gdi::*,
        System::Threading::{GetCurrentProcess, GetProcessTimes},
    },
    core::w,
};

const WIDTH: usize = 1920;
const HEIGHT: usize = 1200;
const FRAMES: usize = 180;
const LINE: i32 = 20;

type Factory = fn() -> Result<Box<dyn Encoder>, Box<dyn Error>>;

pub fn main() -> Result<(), Box<dyn Error>> {
    let settings = settings();
    println!("GPU: {}", HardwareEncoder::new(&settings)?.name());
    let encoders: [(&str, Factory); 2] = [("OpenH264", software), ("GPU", hardware)];
    let page = Page::new(HEIGHT * 4)?;
    let scenes: [(&str, &dyn Fn(usize) -> I420Frame); 5] = [
        ("texto, 1 píxel por cuadro", &|index| page.frame(index)),
        ("texto, 8 píxeles por cuadro", &|index| {
            page.frame(index * 8)
        }),
        ("texto, 40 píxeles por cuadro", &|index| {
            page.frame(index * 40)
        }),
        ("texto que se escribe", &|index| page.typed(index)),
        ("animación", &animation),
    ];
    for (scene, draw) in scenes {
        println!("{scene}");
        let images: Vec<_> = (0..FRAMES).map(draw).collect();
        for (name, factory) in &encoders {
            println!("  {name:<9} {}", measure(&images, factory()?.as_mut())?);
        }
    }
    Ok(())
}

fn settings() -> EncoderSettings {
    EncoderSettings {
        width: WIDTH,
        height: HEIGHT,
        frames_per_second: 60.0,
        bitrate: 20_000_000,
        keyframe_interval: KEYFRAME_INTERVAL,
    }
}

fn software() -> Result<Box<dyn Encoder>, Box<dyn Error>> {
    let encoder = OpenH264Encoder::new(WIDTH, HEIGHT, 60.0, Content::Screen)?;
    Ok(Box::new(encoder))
}

fn hardware() -> Result<Box<dyn Encoder>, Box<dyn Error>> {
    Ok(Box::new(HardwareEncoder::new(&settings())?))
}

fn measure(images: &[I420Frame], encoder: &mut dyn Encoder) -> Result<String, Box<dyn Error>> {
    let mut decoder = OpenH264Decoder::new(WIDTH, HEIGHT)?;
    let mut decoded = I420Frame::default();
    let (mut times, mut quality, mut decode_times) = (Vec::new(), Vec::new(), Vec::new());
    let (mut bytes, mut largest, mut cpu, mut keyframes) = (0, 0, Duration::ZERO, 0);
    let turn = Duration::from_secs(1) / 60;
    for image in images {
        let mut data = Vec::new();
        let start = Instant::now();
        let cpu_start = cpu_time()?;
        let encoded = encoder.encode(image, &mut data)?;
        times.push(start.elapsed().as_secs_f64() * 1000.0);
        cpu += cpu_time()? - cpu_start;
        keyframes += usize::from(encoded == Encoded::Frame { keyframe: true });
        bytes += data.len();
        largest = largest.max(data.len());
        let decoding = Instant::now();
        if !decoder.decode(&data, &mut decoded)? {
            return Err("el cuadro no salió en su misma llamada".into());
        }
        decode_times.push(decoding.elapsed().as_secs_f64() * 1000.0);
        quality.push(psnr(image.planes().y, decoded.planes().y));
        // Al ritmo real: sin descanso, la GPU y el procesador suben de velocidad.
        std::thread::sleep(turn.saturating_sub(start.elapsed()));
    }
    let count = images.len();
    // El primero es más lento y solo ocurre al conectarse.
    let first = times.remove(0);
    Ok(format!(
        "codificar p50 {:5.2} p99 {:5.2} máx {:5.2} (primero {first:5.1}) ms | decodificar p50 {:4.1} p99 {:4.1} ms | {:5.1} Mbps, mayor {:4} KiB, {keyframes} clave | PSNR p1 {:4.1} p50 {:4.1} dB | CPU {:4.2} ms por cuadro",
        percentile(&mut times, 50),
        percentile(&mut times, 99),
        percentile(&mut times, 100),
        percentile(&mut decode_times, 50),
        percentile(&mut decode_times, 99),
        (bytes * 8 * 60) as f64 / count as f64 / 1e6,
        largest / 1024,
        percentile(&mut quality, 1),
        percentile(&mut quality, 50),
        cpu.as_secs_f64() * 1000.0 / count as f64,
    ))
}

/// Página de texto más alta que la pantalla, ya convertida a I420.
struct Page {
    image: Vec<u8>,
    height: usize,
}

impl Page {
    fn new(height: usize) -> Result<Self, Box<dyn Error>> {
        Ok(Self {
            image: draw_text(WIDTH, height)?,
            height,
        })
    }

    /// Lo que se ve al desplazarla `offset` píxeles.
    fn frame(&self, offset: usize) -> I420Frame {
        let top = offset % (self.height - HEIGHT);
        self.convert(&self.image[top * WIDTH * 4..(top + HEIGHT) * WIDTH * 4])
    }

    /// Una página quieta en la que aparece una letra más en cada cuadro.
    fn typed(&self, index: usize) -> I420Frame {
        let mut visible = self.image[..HEIGHT * WIDTH * 4].to_vec();
        let (first, line) = (600, LINE as usize);
        for y in first..first + line {
            let from = (y * WIDTH + (20 + index * 9).min(WIDTH)) * 4;
            visible[from..(y + 1) * WIDTH * 4].fill(255);
        }
        self.convert(&visible)
    }

    fn convert(&self, bgra: &[u8]) -> I420Frame {
        let mut frame = I420Frame::new(WIDTH, HEIGHT).unwrap_or_default();
        if let Some(view) = BgraView::new(bgra, WIDTH * 4, WIDTH, HEIGHT) {
            bgra_to_i420(&view, &mut frame, (0, 0));
        }
        frame
    }
}

/// Degradado con círculos que se mueven, como un video sencillo.
fn animation(index: usize) -> I420Frame {
    let mut frame = I420Frame::new(WIDTH, HEIGHT).unwrap_or_default();
    let time = index as f32 / 60.0;
    let balls: Vec<_> = (0..12)
        .map(|ball| {
            let phase = ball as f32 * 0.7;
            (
                960.0 + 800.0 * (time * (1.0 + phase * 0.3) + phase).sin(),
                600.0 + 450.0 * (time * (1.4 + phase * 0.2) + phase).cos(),
                (60 + ball * 14) as u8,
            )
        })
        .collect();
    let planes = frame.planes_mut();
    for (y, row) in planes.y.chunks_mut(WIDTH).enumerate() {
        for (x, value) in row.iter_mut().enumerate() {
            let wave = ((x as f32 * 0.01 + time * 3.0).sin()
                + (y as f32 * 0.013 - time * 2.0).cos())
                * 30.0;
            // Grano, como el de una cámara: nada queda exactamente igual.
            let grain = (((x * 31 + y * 17 + index * 7) * 2_654_435_761_usize) >> 13) & 3;
            *value = (120.0 + wave) as u8 + grain as u8;
            for &(ball_x, ball_y, luma) in &balls {
                if (x as f32 - ball_x).powi(2) + (y as f32 - ball_y).powi(2) < 4900.0 {
                    *value = luma + 40;
                }
            }
        }
    }
    planes.u.fill((110 + index % 20) as u8);
    planes.v.fill(140);
    frame
}

/// Texto con el suavizado normal de Windows, en BGRA.
fn draw_text(width: usize, height: usize) -> Result<Vec<u8>, Box<dyn Error>> {
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width as i32,
            // Negativo: la primera fila es la de arriba.
            biHeight: -(height as i32),
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = ptr::null_mut();
    // SAFETY: crea un contexto en memoria, sin relación con la pantalla.
    let context = unsafe { CreateCompatibleDC(None) };
    // SAFETY: `info` y `bits` viven durante la llamada.
    let bitmap = unsafe { CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0) }?;
    // SAFETY: los dos objetos son válidos.
    unsafe { SelectObject(context, bitmap.into()) };
    let area = RECT {
        left: 0,
        top: 0,
        right: width as i32,
        bottom: height as i32,
    };
    // SAFETY: devuelve un pincel del sistema, que no se libera.
    let white = unsafe { GetStockObject(WHITE_BRUSH) };
    // SAFETY: el contexto y el pincel son válidos.
    unsafe { FillRect(context, &area, HBRUSH(white.0)) };
    // SAFETY: crea una letra del sistema; no recibe más punteros que el nombre.
    let font = unsafe {
        CreateFontW(
            16,
            0,
            0,
            0,
            400,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            0,
            w!("Segoe UI"),
        )
    };
    // SAFETY: los dos objetos son válidos.
    unsafe { SelectObject(context, font.into()) };
    let words = [
        "pantalla",
        "receptor",
        "codificar",
        "red local",
        "cuadro clave",
        "retraso",
        "fn main()",
        "0x1F4A",
        "configuración",
        "{ ancho: 1920 }",
        "imagen",
        "equipo",
        "Mbps",
        "texto nítido",
    ];
    for row in 0..height as i32 / LINE {
        let color = [0x00_0000, 0x80_2000, 0x00_4080, 0x40_4040][row as usize % 4];
        // SAFETY: el contexto es válido.
        unsafe { SetTextColor(context, COLORREF(color)) };
        let mut line = String::new();
        let mut seed = row as usize * 7 + 3;
        while line.len() < 240 {
            seed = seed * 31 % 1009;
            line.push_str(words[seed % words.len()]);
            line.push(' ');
        }
        let line: Vec<u16> = line.encode_utf16().collect();
        // SAFETY: el texto vive durante la llamada, que solo dibuja en memoria.
        let _ = unsafe { TextOutW(context, 20, row * LINE, &line) };
    }
    // SAFETY: obliga a terminar el dibujo antes de leer la memoria.
    let _ = unsafe { GdiFlush() };
    // SAFETY: Windows reservó ancho * alto * 4 bytes, que viven hasta borrar el mapa.
    let image =
        unsafe { std::slice::from_raw_parts(bits.cast::<u8>(), width * height * 4) }.to_vec();
    // SAFETY: se borra una vez y ya no se usa.
    let _ = unsafe { DeleteDC(context) };
    // SAFETY: igual que la anterior; ningún contexto lo tiene seleccionado.
    let _ = unsafe { DeleteObject(bitmap.into()) };
    // SAFETY: igual que la anterior.
    let _ = unsafe { DeleteObject(font.into()) };
    Ok(image)
}

/// Tiempo de procesador gastado por todo el programa.
fn cpu_time() -> Result<Duration, Box<dyn Error>> {
    let mut times = [FILETIME::default(); 4];
    let [created, ended, kernel, user] = &mut times;
    // SAFETY: devuelve un identificador fijo del propio proceso.
    let process = unsafe { GetCurrentProcess() };
    // SAFETY: los cuatro punteros son de variables locales.
    unsafe { GetProcessTimes(process, created, ended, kernel, user) }?;
    let ticks =
        |time: &FILETIME| u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime);
    Ok(Duration::from_nanos((ticks(kernel) + ticks(user)) * 100))
}

fn psnr(a: &[u8], b: &[u8]) -> f64 {
    let error: u64 = a
        .iter()
        .zip(b)
        .map(|(&a, &b)| u64::from(a.abs_diff(b)).pow(2))
        .sum();
    // 99 dB representa una copia exacta.
    if error == 0 {
        return 99.0;
    }
    10.0 * (255.0_f64.powi(2) * a.len() as f64 / error as f64).log10()
}

fn percentile(values: &mut [f64], percent: usize) -> f64 {
    values.sort_unstable_by(f64::total_cmp);
    values
        .get((values.len() * percent).div_ceil(100).saturating_sub(1))
        .copied()
        .unwrap_or(f64::NAN)
}
