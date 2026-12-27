//! Why `OpenJOC` could not bind a JOC carrier's objects, kept as report rows so a
//! listener can describe the stream upstream without sharing the media.
//! This only describes a refusal; `objects::admit_metadata` decides it.
use openjoc_eac3::JocMetadataFrame;
use openjoc_oamd::{
    OAMD_PAYLOAD_ID, OamdDecoderConfig, OamdElement, OamdElementMetadata, OamdParseProfile,
    OamdPayload, ObjectClass, ParsedOamdProof,
};
use openjoc_scene::BindingCodecProfile;

pub(super) type Row = (&'static str, String);

/// The carrier was parsed, but belongs to no profile that admits object binding.
#[derive(Debug)]
pub(super) struct Refusal(pub(super) Vec<Row>);

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("OpenJOC does not admit object binding for this carrier profile")
    }
}

impl std::error::Error for Refusal {}

impl Refusal {
    pub(super) fn new(
        metadata: &JocMetadataFrame,
        oamd: &OamdPayload,
        syntax: OamdParseProfile,
    ) -> Self {
        let deviations = &metadata.deviations;
        let joc = metadata.validation_profile;
        // Ask the classifier's own rules whether the elements alone were at fault.
        let elements_at_fault =
            openjoc_api::classify_binding_codec_profile(joc, syntax, deviations, true)
                != BindingCodecProfile::Unsupported
                || openjoc_api::admits_relaxed_compat_subset(joc, syntax, deviations, true);
        let cause = if !elements_at_fault {
            "Carrier deviations are outside the OpenJOC compatibility profile"
        } else if oamd.elements.iter().any(|entry| {
            // The parser accepts an explicit zero. The binding classifier requires absence.
            matches!(&entry.element, OamdElement::OpaqueObservedKnownElement(trim)
                if trim.alternate_data_id.is_some())
        }) {
            "Opaque warp=3 trim must omit alternate_data_id"
        } else {
            "OAMD elements are not exactly one object element and one opaque warp=3 trim element"
        };
        let strict =
            ParsedOamdProof::parse_with_config(&metadata.oamd, OamdDecoderConfig::default())
                .map_or_else(|error| error.to_string(), |_| "Accepted".into());
        let bed = oamd
            .object_classes
            .iter()
            .filter(|class| **class == ObjectClass::BedOrIsf)
            .count();
        Self(vec![
            ("Binding refused because", cause.into()),
            ("OAMD elements", list(oamd.elements.iter().map(element))),
            (
                "OAMD objects",
                format!(
                    "{} bed or ISF, {} dynamic",
                    bed,
                    oamd.object_classes.len() - bed
                ),
            ),
            ("OAMD strict parse", strict),
            (
                "OAMD sample offset",
                metadata
                    .oamd_sample_offset()
                    .map_or_else(|| "None".into(), |offset| offset.to_string()),
            ),
            (
                "JOC carrier deviations",
                list(deviations.iter().map(|d| {
                    let payload = if d.payload_id == OAMD_PAYLOAD_ID {
                        "OAMD"
                    } else {
                        "JOC"
                    };
                    format!(
                        "{payload} {}={} (ETSI {})",
                        d.field, d.actual, d.expected_by_etsi
                    )
                })),
            ),
        ])
    }
}

fn element(metadata: &OamdElementMetadata) -> String {
    let id = metadata.id;
    let description = match &metadata.element {
        OamdElement::Objects(_) => format!("{id}: objects"),
        OamdElement::Trim(trim) => format!("{id}: trim, warp {:?}", trim.warp_mode),
        OamdElement::OpaqueObservedKnownElement(opaque) => {
            format!("{id}: opaque trim, warp={}", opaque.raw_warp)
        }
        OamdElement::Extended(_) => format!("{id}: extended objects"),
        OamdElement::Unknown(bits) => format!("{id}: unknown, {} bits", bits.bit_len),
    };
    match metadata.alternate_data_id {
        Some(alternate) => format!("{description}, alternate_data_id={alternate}"),
        None => description,
    }
}

fn list(items: impl Iterator<Item = String>) -> String {
    let text = items.collect::<Vec<_>>().join("; ");
    if text.is_empty() { "None".into() } else { text }
}
