//! Recover a bounded EMDF container split across two skip fields in an Annex J D0.
use super::Au;
use openjoc_eac3::{
    Eac3Error, ParsedJocAccessUnit, StreamType, inspect_audio_block_carriers,
    parse_aux_joc_access_unit, parse_bsi, parse_joc_access_unit, parse_joc_addbsi,
};
use openjoc_emdf::{CarrierClassification, EmdfContainer, EmdfError, classify_emdf_carrier};

const MAX_SKIP_BYTES: usize = (1 << 9) - 1;
const EMDF_HEADER_BYTES: usize = 4;

pub(super) fn parse(au: &Au) -> Result<Option<ParsedJocAccessUnit>, Eac3Error> {
    parse_joc_access_unit(&au.bytes, &au.frames, au.unit).or_else(|error| {
        if let Eac3Error::Emdf(EmdfError::TruncatedContainer {
            declared,
            available,
        }) = &error
            && *available == MAX_SKIP_BYTES - EMDF_HEADER_BYTES
        {
            return split_carrier(au, *declared).map(Some).ok_or(error);
        }
        Err(error)
    })
}

fn split_carrier(au: &Au, declared: usize) -> Option<ParsedJocAccessUnit> {
    let [i0, d0] = au.frames.as_slice() else {
        return None;
    };
    if i0.header.stream_type != StreamType::LegacyIndependent
        || d0.header.stream_type != StreamType::Dependent
        || !matches!(
            parse_aux_joc_access_unit(&au.bytes, &au.frames, au.unit),
            Err(Eac3Error::MissingJocCarrier { required_frame: 1 })
        )
    {
        return None;
    }

    let frame = &au.bytes[d0.offset..d0.offset + d0.header.frame_size];
    let bsi = parse_bsi(frame).ok()?;
    let extension = parse_joc_addbsi(bsi.addbsi.as_deref()?).ok()?;
    let mut fields = Vec::new();
    let report = inspect_audio_block_carriers(frame, |block| {
        if let Some(field) = &block.skip_field {
            fields.push((block.block_index, field.bytes.clone()));
        }
    })
    .ok()?;
    if report.unresolved_blocks != 0 || report.malformed_mantissa_count != 0 {
        return None;
    }
    Some(ParsedJocAccessUnit {
        carrier_frame: 1,
        sample_rate: au.unit.sample_rate,
        samples: au.unit.samples,
        complexity_index: extension.complexity_index,
        emdf: join_skip_fields(&fields, declared)?,
    })
}

fn join_skip_fields(fields: &[(usize, Vec<u8>)], declared: usize) -> Option<EmdfContainer> {
    let [(first_block, first), (next_block, next)] = fields else {
        return None;
    };
    if *next_block != first_block + 1
        || first.len() != MAX_SKIP_BYTES
        || first.len() + next.len() != EMDF_HEADER_BYTES + declared
        || matches!(
            classify_emdf_carrier(next),
            CarrierClassification::Parsed(_) | CarrierClassification::TrailingData { .. }
        )
    {
        return None;
    }
    match classify_emdf_carrier(&[first.as_slice(), next.as_slice()].concat()) {
        CarrierClassification::Parsed(parsed) => Some(parsed.container),
        _ => None,
    }
}
