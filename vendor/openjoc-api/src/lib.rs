//! The player's subset of the Apache-2.0 OpenJOC API. The binding classifier is
//! copied from the [pinned upstream source](https://github.com/SakuzyPeng/OpenJOC/blob/ae8edb718308513eb520af114bfccf0ee23f2597/crates/openjoc-api/src/lib.rs).
//! Keep it in sync when updating the OpenJOC decoder.

use openjoc_eac3::JocMetadataFrame;
use openjoc_emdf::{
    JOC_PAYLOAD_ID, JocProfileDeviation, JocProfileField, JocProfileValue, JocValidationProfile,
};
use openjoc_oamd::{OAMD_PAYLOAD_ID, OamdElement, OamdError, OamdParseProfile, OamdPayload};
use openjoc_scene::BindingCodecProfile;

const OBSERVED_COMPAT_DEVIATIONS: [(u64, JocProfileField, JocProfileValue, JocProfileValue); 7] = [
    (
        OAMD_PAYLOAD_ID,
        JocProfileField::CodecDataPresent,
        JocProfileValue::Bool(false),
        JocProfileValue::Bool(true),
    ),
    (
        OAMD_PAYLOAD_ID,
        JocProfileField::PayloadFrameAligned,
        JocProfileValue::Bool(false),
        JocProfileValue::Bool(true),
    ),
    (
        OAMD_PAYLOAD_ID,
        JocProfileField::CreateDuplicate,
        JocProfileValue::Absent,
        JocProfileValue::Bool(false),
    ),
    (
        OAMD_PAYLOAD_ID,
        JocProfileField::RemoveDuplicate,
        JocProfileValue::Absent,
        JocProfileValue::Bool(false),
    ),
    (
        OAMD_PAYLOAD_ID,
        JocProfileField::Priority,
        JocProfileValue::Absent,
        JocProfileValue::Unsigned(0),
    ),
    (
        OAMD_PAYLOAD_ID,
        JocProfileField::ProcessingAllowed,
        JocProfileValue::Absent,
        JocProfileValue::Unsigned(0),
    ),
    (
        JOC_PAYLOAD_ID,
        JocProfileField::CodecDataPresent,
        JocProfileValue::Bool(false),
        JocProfileValue::Bool(true),
    ),
];

fn exact_observed_compat_deviations(deviations: &[JocProfileDeviation]) -> bool {
    deviations.len() == OBSERVED_COMPAT_DEVIATIONS.len()
        && OBSERVED_COMPAT_DEVIATIONS.iter().all(|expected| {
            deviations
                .iter()
                .filter(|actual| {
                    (
                        actual.payload_id,
                        actual.field,
                        actual.actual,
                        actual.expected_by_etsi,
                    ) == *expected
                })
                .count()
                == 1
        })
}

fn exact_opaque_warp3_element(oamd: &OamdPayload) -> bool {
    let mut object_elements = 0_usize;
    let mut opaque_warp3_elements = 0_usize;
    for metadata in &oamd.elements {
        match &metadata.element {
            OamdElement::Objects(_) => object_elements += 1,
            OamdElement::OpaqueObservedKnownElement(element) => {
                if metadata.id != 2
                    || element.element_id != 2
                    || element.alternate_data_id.is_some()
                    || element.raw_warp != 3
                    || element.first_parser_error != (OamdError::ReservedWarpMode { code: 3 })
                    || element.preservation_status != "opaque_lossless_bounded"
                    || element.interpretation_status != "unresolved"
                    || element.deviation_code != "LOGIC_OAMD_RESERVED_TRIM_WARP_3"
                    || element.continuation_element_relative_start_bit
                        >= element.continuation_element_relative_end_bit
                    || element.continuation_payload_start_bit
                        >= element.continuation_payload_end_bit
                {
                    return false;
                }
                opaque_warp3_elements += 1;
            }
            OamdElement::Trim(_) | OamdElement::Extended(_) | OamdElement::Unknown(_) => {
                return false;
            }
        }
    }
    object_elements == 1 && opaque_warp3_elements == 1 && oamd.elements.len() == 2
}

/// Shared exact clean-room carrier classifier used by the API and CLI.
#[doc(hidden)]
#[must_use]
pub fn classify_binding_codec_profile(
    joc_profile: JocValidationProfile,
    oamd_profile: OamdParseProfile,
    deviations: &[JocProfileDeviation],
    has_exact_opaque_warp3: bool,
) -> BindingCodecProfile {
    if joc_profile == JocValidationProfile::EtsiStrict
        && oamd_profile == OamdParseProfile::EtsiStrict
        && deviations.is_empty()
    {
        BindingCodecProfile::EAc3JocObservedOrdinary
    } else if joc_profile == JocValidationProfile::ObservedVendorCompat
        && oamd_profile == OamdParseProfile::ObservedVendorCompat
        && exact_observed_compat_deviations(deviations)
        && has_exact_opaque_warp3
    {
        BindingCodecProfile::EAc3JocObservedOrdinaryCompatWarp3
    } else {
        BindingCodecProfile::Unsupported
    }
}

/// Applies the shared exact carrier classifier to one parsed metadata frame.
#[doc(hidden)]
#[must_use]
pub fn classify_binding_codec_profile_for_frame(
    metadata: &JocMetadataFrame,
    parsed_oamd: &OamdPayload,
    joc_profile: JocValidationProfile,
    oamd_profile: OamdParseProfile,
) -> BindingCodecProfile {
    classify_binding_codec_profile(
        joc_profile,
        oamd_profile,
        &metadata.deviations,
        exact_opaque_warp3_element(parsed_oamd),
    )
}

// Player extension, not upstream: the classifier above stays a verbatim copy.

/// Whether the player admits a carrier that upstream classifies as unsupported
/// only because its deviations are a strict subset of the observed
/// compatibility family. Each listed deviation may occur at most once, and the
/// exact opaque warp-3 element is still required.
///
/// OpenJOC has not validated row `j` to OAMD dynamic object `j` for such a
/// carrier. The caller must label the binding as relaxed.
#[must_use]
pub fn admits_relaxed_compat_subset(
    joc_profile: JocValidationProfile,
    oamd_profile: OamdParseProfile,
    deviations: &[JocProfileDeviation],
    has_exact_opaque_warp3: bool,
) -> bool {
    let mut used = [false; OBSERVED_COMPAT_DEVIATIONS.len()];
    joc_profile == JocValidationProfile::ObservedVendorCompat
        && oamd_profile == OamdParseProfile::ObservedVendorCompat
        && has_exact_opaque_warp3
        && deviations.len() < OBSERVED_COMPAT_DEVIATIONS.len()
        && deviations.iter().all(|actual| {
            let found = OBSERVED_COMPAT_DEVIATIONS.iter().position(|expected| {
                (
                    actual.payload_id,
                    actual.field,
                    actual.actual,
                    actual.expected_by_etsi,
                ) == *expected
            });
            found.is_some_and(|index| !std::mem::replace(&mut used[index], true))
        })
}

/// [`admits_relaxed_compat_subset`] applied to one parsed metadata frame.
#[must_use]
pub fn admits_relaxed_compat_subset_for_frame(
    metadata: &JocMetadataFrame,
    parsed_oamd: &OamdPayload,
    joc_profile: JocValidationProfile,
    oamd_profile: OamdParseProfile,
) -> bool {
    admits_relaxed_compat_subset(
        joc_profile,
        oamd_profile,
        &metadata.deviations,
        exact_opaque_warp3_element(parsed_oamd),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deviation(index: usize) -> JocProfileDeviation {
        let (payload_id, field, actual, expected_by_etsi) = OBSERVED_COMPAT_DEVIATIONS[index];
        JocProfileDeviation {
            payload_id,
            field,
            actual,
            expected_by_etsi,
        }
    }

    const COMPAT: (JocValidationProfile, OamdParseProfile) = (
        JocValidationProfile::ObservedVendorCompat,
        OamdParseProfile::ObservedVendorCompat,
    );

    #[test]
    fn relaxed_rule_admits_only_strict_subsets_with_warp3() {
        let (joc, oamd) = COMPAT;
        // The observed legacy-pair carrier: codec data absent on OAMD and JOC.
        let pair = [deviation(0), deviation(6)];
        assert!(admits_relaxed_compat_subset(joc, oamd, &pair, true));
        assert_eq!(
            classify_binding_codec_profile(joc, oamd, &pair, true),
            BindingCodecProfile::Unsupported
        );
        assert!(admits_relaxed_compat_subset(joc, oamd, &[], true));
        assert!(!admits_relaxed_compat_subset(joc, oamd, &pair, false));
        assert!(!admits_relaxed_compat_subset(
            joc,
            OamdParseProfile::EtsiStrict,
            &pair,
            true
        ));
        assert!(!admits_relaxed_compat_subset(
            joc,
            oamd,
            &[deviation(0), deviation(0)],
            true
        ));
        let all: Vec<_> = (0..OBSERVED_COMPAT_DEVIATIONS.len())
            .map(deviation)
            .collect();
        assert!(!admits_relaxed_compat_subset(joc, oamd, &all, true));
        let mut foreign = deviation(0);
        foreign.actual = JocProfileValue::Bool(true);
        assert!(!admits_relaxed_compat_subset(joc, oamd, &[foreign], true));
    }
}
