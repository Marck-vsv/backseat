//! Leitura do fluxo H.264 em Annex B. Lógica pura.

const SPS: u8 = 7;
const PPS: u8 = 8;
const KEY_SLICE: u8 = 5;

const START_CODE: [u8; 4] = [0, 0, 0, 1];

/// Unidades (NAL) do pacote, sem os marcadores de início.
fn units(data: &[u8]) -> impl Iterator<Item = &[u8]> {
    let mut starts = Vec::new();
    let mut index = 0;
    while index + 3 <= data.len() {
        if data[index..index + 3] == [0, 0, 1] {
            starts.push(index + 3);
            index += 3;
        } else {
            index += 1;
        }
    }
    let ends: Vec<_> = starts
        .iter()
        .skip(1)
        .map(|start| start - 3)
        .chain([data.len()])
        .collect();
    starts.into_iter().zip(ends).filter_map(|(start, end)| {
        // Uma unidade nunca termina em zero: os que sobram são do próximo marcador.
        let unit = &data[start..end];
        let length = unit.iter().rposition(|&byte| byte != 0)? + 1;
        Some(&unit[..length])
    })
}

fn kind(unit: &[u8]) -> u8 {
    unit[0] & 0x1f
}

pub struct AccessUnit {
    pub data: Vec<u8>,
    pub key: bool,
}

/// Prepara a saída do codificador para cifrar e enviar.
///
/// - Todo marcador passa a ter 4 bytes. O WebRTC remonta o quadro assim do outro
///   lado, e com marcadores de 3 bytes, como os da Intel, o conteúdo mudaria no
///   caminho e a decifração falharia.
/// - Quadros-chave sempre levam os parâmetros, para quem entra no meio. Se o
///   codificador não os repetir, eles vêm de `header`.
pub fn prepare(data: &[u8], header: &[u8]) -> AccessUnit {
    let kinds: Vec<_> = units(data).map(kind).collect();
    let key = kinds.contains(&KEY_SLICE);
    let missing = key && !(kinds.contains(&SPS) && kinds.contains(&PPS));
    let parameters = missing.then(|| units(header)).into_iter().flatten();
    let mut prepared = Vec::with_capacity(data.len() + header.len() + 16);
    for unit in parameters.chain(units(data)) {
        prepared.extend(START_CODE);
        prepared.extend(unit);
    }
    AccessUnit {
        data: prepared,
        key,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEADER: [u8; 11] = [0, 0, 0, 1, 0x67, 5, 0, 0, 1, 0x68, 9];

    #[test]
    fn every_start_code_gets_four_bytes() {
        let mixed = [0, 0, 1, 0x41, 7, 0, 0, 0, 1, 0x41, 8, 0, 0, 1, 0x41, 9];
        let expected = [
            0, 0, 0, 1, 0x41, 7, 0, 0, 0, 1, 0x41, 8, 0, 0, 0, 1, 0x41, 9,
        ];
        let unit = prepare(&mixed, &HEADER);
        assert_eq!(unit.data, expected);
        assert!(!unit.key);
        // Preparar de novo não muda nada, como acontece ao remontar no destino.
        assert_eq!(prepare(&unit.data, &HEADER).data, expected);
    }

    #[test]
    fn escaped_zeros_inside_a_unit_are_kept() {
        let data = [0, 0, 0, 1, 0x41, 0, 0, 3, 1, 0, 0, 3, 7];
        assert_eq!(prepare(&data, &[]).data, data);
    }

    #[test]
    fn key_frames_get_the_missing_parameters() {
        let expected = [
            0, 0, 0, 1, 0x67, 5, 0, 0, 0, 1, 0x68, 9, 0, 0, 0, 1, 0x65, 7,
        ];
        let unit = prepare(&[0, 0, 1, 0x65, 7], &HEADER);
        assert!(unit.key);
        assert_eq!(unit.data, expected);
        assert_eq!(prepare(&expected, &HEADER).data, expected);
    }

    #[test]
    fn incomplete_data_does_not_panic() {
        for data in [&[][..], &[0, 0], &[0, 0, 1], &[0, 0, 1, 0, 0, 1], &[9, 9]] {
            assert!(prepare(data, &[]).data.is_empty());
        }
    }
}
