//! Completa la información de color del video. El codificador de Intel indica el rango,
//! pero no qué colores son, aunque se le pida.

/// BT.709 en colores, curva y matriz, como los numera H.264.
const BT709: u32 = 0x01_01_01;
const NAL_SPS: u8 = 7;
const PROFILE_BASELINE: u32 = 66;
const EXTENDED_ASPECT_RATIO: u32 = 255;

/// Declara BT.709 en el SPS de un cuadro en formato Annex B. Si no lo entiende o ya lo
/// declara, no toca nada: el video se ve igual, solo pierde esa indicación.
pub fn declare_bt709(data: &mut Vec<u8>) {
    let Some((start, end)) = find_sps(data) else {
        return;
    };
    let Some(changed) = data.get(start..end).and_then(with_description) else {
        return;
    };
    data.splice(start..end, changed);
}

/// Dónde empieza y termina el SPS, sin el código de inicio.
fn find_sps(data: &[u8]) -> Option<(usize, usize)> {
    let is_start = |bytes: &[u8]| bytes == [0, 0, 1];
    let start = data
        .windows(4)
        .position(|bytes| is_start(&bytes[..3]) && bytes[3] & 0x1F == NAL_SPS)?
        + 3;
    let length = data[start..]
        .windows(3)
        .position(is_start)
        .unwrap_or(data.len() - start);
    // Los ceros del final son del siguiente código de inicio o relleno.
    let used = data[start..start + length]
        .iter()
        .rposition(|&byte| byte != 0)?
        + 1;
    Some((start, start + used))
}

fn with_description(sps: &[u8]) -> Option<Vec<u8>> {
    let raw = unescape(sps);
    let flag = description_flag(&raw)?;
    // El indicador y 24 bits más. Lo que sigue se mueve tres bytes exactos.
    let mut bits = Bits::new(&raw);
    let mut out = vec![0; raw.len() + 3];
    for position in 0..raw.len() * 8 {
        let value = if position == flag { 1 } else { bits.peek()? };
        bits.position += 1;
        let target = if position > flag {
            position + 24
        } else {
            position
        };
        set_bit(&mut out, target, value);
    }
    for index in 0..24 {
        set_bit(&mut out, flag + 1 + index, BT709 >> (23 - index) & 1);
    }
    Some(escape(&out))
}

fn set_bit(out: &mut [u8], position: usize, value: u32) {
    if let Some(byte) = out.get_mut(position / 8) {
        *byte |= (value as u8) << (7 - position % 8);
    }
}

/// Posición del indicador que dice si hay descripción de color, si está en cero.
fn description_flag(raw: &[u8]) -> Option<usize> {
    let mut bits = Bits::new(raw);
    bits.take(8)?;
    // Otros perfiles llevan campos que aquí no se interpretan.
    if bits.take(8)? != PROFILE_BASELINE {
        return None;
    }
    bits.take(16)?; // restricciones y nivel
    bits.golomb()?; // identificador
    bits.golomb()?; // contador de cuadros
    match bits.golomb()? {
        0 => {
            bits.golomb()?;
        }
        2 => {}
        _ => return None,
    }
    bits.golomb()?; // referencias
    bits.take(1)?;
    bits.golomb()?; // ancho
    bits.golomb()?; // alto
    if bits.take(1)? == 0 {
        return None; // entrelazado
    }
    bits.take(1)?;
    if bits.take(1)? == 1 {
        for _ in 0..4 {
            bits.golomb()?; // recorte
        }
    }
    if bits.take(1)? == 0 {
        return None; // sin información adicional
    }
    if bits.take(1)? == 1 && bits.take(8)? == EXTENDED_ASPECT_RATIO {
        bits.take(32)?;
    }
    if bits.take(1)? == 1 {
        bits.take(1)?;
    }
    if bits.take(1)? == 0 {
        return None; // sin tipo de señal
    }
    bits.take(4)?; // formato y rango
    (bits.peek()? == 0).then_some(bits.position)
}

struct Bits<'a> {
    data: &'a [u8],
    position: usize,
}

impl<'a> Bits<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, position: 0 }
    }

    fn peek(&self) -> Option<u32> {
        let byte = self.data.get(self.position / 8)?;
        Some(u32::from(byte >> (7 - self.position % 8) & 1))
    }

    fn take(&mut self, count: usize) -> Option<u32> {
        let mut value = 0;
        for _ in 0..count {
            value = value << 1 | self.peek()?;
            self.position += 1;
        }
        Some(value)
    }

    /// Número de longitud variable (Exp-Golomb).
    fn golomb(&mut self) -> Option<u32> {
        let mut zeros = 0;
        while self.take(1)? == 0 {
            zeros += 1;
            if zeros > 31 {
                return None;
            }
        }
        Some((1 << zeros) - 1 + self.take(zeros)?)
    }
}

/// Quita los bytes que evitan confundir los datos con un código de inicio.
fn unescape(data: &[u8]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::with_capacity(data.len());
    let mut zeros = 0;
    for &byte in data {
        if zeros >= 2 && byte == 3 {
            zeros = 0;
            continue;
        }
        zeros = if byte == 0 { zeros + 1 } else { 0 };
        out.push(byte);
    }
    out
}

fn escape(data: &[u8]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::with_capacity(data.len() + 4);
    let mut zeros = 0;
    for &byte in data {
        if zeros >= 2 && byte <= 3 {
            out.push(3);
            zeros = 0;
        }
        zeros = if byte == 0 { zeros + 1 } else { 0 };
        out.push(byte);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// SPS de Intel para 1920x1080, seguido de un PPS.
    const INTEL: [u8; 56] = [
        0, 0, 0, 1, 0x27, 0x42, 0x40, 0x2a, 0x95, 0xb0, 0x1e, 0x00, 0x89, 0xf9, 0x70, 0x14, 0x08,
        0, 0, 3, 0, 8, 0, 0, 3, 0, 8, 0x40, 0, 0, 0, 1, 0x28, 0xce, 0x3c, 0x80, 0, 0, 0, 1, 0x25,
        0x88, 0x80, 0x4f, 0x11, 0x28, 0xa0, 1, 2, 3, 4, 5, 6, 7, 8, 9,
    ];

    fn sps(data: &[u8]) -> Vec<u8> {
        let (start, end) = find_sps(data).unwrap();
        unescape(&data[start..end])
    }

    #[test]
    fn agrega_la_descripcion_y_conserva_lo_demas() {
        let mut data = INTEL.to_vec();
        let before = sps(&data);
        let flag = description_flag(&before).unwrap();
        declare_bt709(&mut data);
        let after = sps(&data);
        assert_eq!(after.len(), before.len() + 3);
        // El indicador ya está puesto: repetirlo no cambia nada.
        assert_eq!(description_flag(&after), None);
        let mut twice = data.clone();
        declare_bt709(&mut twice);
        assert_eq!(twice, data);

        let read = |data: &[u8], from: usize, count: usize| {
            let mut bits = Bits {
                data,
                position: from,
            };
            bits.take(count).unwrap()
        };
        assert_eq!(read(&after, flag, 1), 1);
        assert_eq!(read(&after, flag + 1, 24), BT709);
        for position in flag + 1..before.len() * 8 {
            assert_eq!(read(&after, position + 24, 1), read(&before, position, 1));
        }
        // Lo que va detrás del SPS sigue intacto.
        assert!(data.ends_with(&INTEL[28..]));
    }

    #[test]
    fn lo_que_no_entiende_se_queda_igual() {
        let mut other_profile = INTEL.to_vec();
        other_profile[5] = 100;
        for data in [
            Vec::new(),
            vec![0, 0, 1],
            vec![0, 0, 1, 0x27],
            other_profile,
        ] {
            let mut changed = data.clone();
            declare_bt709(&mut changed);
            assert_eq!(changed, data);
        }
        // Cortado por cualquier sitio, no falla.
        for length in 0..INTEL.len() {
            declare_bt709(&mut INTEL[..length].to_vec());
        }
    }

    #[test]
    fn protege_los_ceros_seguidos() {
        let raw = [1, 0, 0, 0, 0, 0, 1, 0, 0, 3, 0, 0, 4];
        let escaped = escape(&raw);
        assert!(
            !escaped
                .windows(3)
                .any(|bytes| bytes[..2] == [0, 0] && bytes[2] < 3)
        );
        assert_eq!(unescape(&escaped), raw);
    }
}
