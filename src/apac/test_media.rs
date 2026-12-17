//! Small synthetic streams shared by decoder and video-export tests.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    reason = "the fixtures have small, known packet sizes and sample rates"
)]

pub(crate) fn hex(text: &str) -> Vec<u8> {
    text.as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect()
}

pub(crate) fn fixtures() -> Vec<serde_json::Value> {
    serde_json::from_str::<serde_json::Value>(include_str!(
        "../../tests/fixtures/apac-channels.json"
    ))
    .unwrap()["fixtures"]
        .as_array()
        .unwrap()
        .clone()
}

pub(crate) fn caf(cookie: &[u8], packet: &[u8], packets: u32) -> Vec<u8> {
    fn chunk(out: &mut Vec<u8>, tag: [u8; 4], body: &[u8]) {
        out.extend(tag);
        out.extend((body.len() as u64).to_be_bytes());
        out.extend(body);
    }
    let config = apac_core::Config::parse(cookie).unwrap();
    let info = apac_core::Decoder::new(&config).unwrap();
    let mut out = b"caff\0\x01\0\0".to_vec();
    let mut desc = (info.info().sample_rate_hz as f64).to_be_bytes().to_vec();
    for word in [
        u32::from_be_bytes(*b"apac"),
        0,
        0,
        1024,
        info.info().channel_count,
        0,
    ] {
        desc.extend(word.to_be_bytes());
    }
    chunk(&mut out, *b"desc", &desc);
    chunk(&mut out, *b"kuki", cookie);
    let mut table = u64::from(packets).to_be_bytes().to_vec();
    table.extend((u64::from(packets) * 1024 - 500).to_be_bytes());
    table.extend(300u32.to_be_bytes());
    table.extend(200u32.to_be_bytes());
    let mut size = packet.len();
    let mut varint = vec![(size & 127) as u8];
    size >>= 7;
    while size != 0 {
        varint.insert(0, (size & 127) as u8 | 128);
        size >>= 7;
    }
    for _ in 0..packets {
        table.extend(&varint);
    }
    chunk(&mut out, *b"pakt", &table);
    let mut data = vec![0; 4];
    for _ in 0..packets {
        data.extend(packet);
    }
    chunk(&mut out, *b"data", &data);
    out
}
