//! Canonical WAV headers for 16-bit mono PCM — the one audio container
//! both STT paths and the diagnostic last-utterance dump use.

/// 44-byte canonical WAV header for 16-bit mono PCM. `data_len` is the
/// payload size in bytes (`u32::MAX` for a streamed file of unknown length).
pub(crate) fn wav_header(data_len: u32, rate: u32) -> [u8; 44] {
    let mut h = [0u8; 44];
    h[0..4].copy_from_slice(b"RIFF");
    h[4..8].copy_from_slice(&data_len.saturating_add(36).to_le_bytes());
    h[8..12].copy_from_slice(b"WAVE");
    h[12..16].copy_from_slice(b"fmt ");
    h[16..20].copy_from_slice(&16u32.to_le_bytes());
    h[20..22].copy_from_slice(&1u16.to_le_bytes()); // PCM
    h[22..24].copy_from_slice(&1u16.to_le_bytes()); // mono
    h[24..28].copy_from_slice(&rate.to_le_bytes());
    h[28..32].copy_from_slice(&(rate * 2).to_le_bytes()); // byte rate
    h[32..34].copy_from_slice(&2u16.to_le_bytes()); // block align
    h[34..36].copy_from_slice(&16u16.to_le_bytes()); // bits per sample
    h[36..40].copy_from_slice(b"data");
    h[40..44].copy_from_slice(&data_len.to_le_bytes());
    h
}

/// Wrap raw 16-bit mono PCM in a WAV container, one allocation.
pub(crate) fn with_wav_header(pcm: &[u8], rate: u32) -> Vec<u8> {
    let mut wav = Vec::with_capacity(44 + pcm.len());
    wav.extend_from_slice(&wav_header(pcm.len() as u32, rate));
    wav.extend_from_slice(pcm);
    wav
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_round_trip() {
        let pcm = vec![0xABu8; 1000];
        let wav = with_wav_header(&pcm, 16000);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(u32::from_le_bytes(wav[24..28].try_into().unwrap()), 16000);
        assert_eq!(u32::from_le_bytes(wav[40..44].try_into().unwrap()) as usize, pcm.len());
        assert_eq!(&wav[44..], pcm.as_slice());
    }
}
