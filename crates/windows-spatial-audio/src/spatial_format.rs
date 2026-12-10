//! Match each `MMDevice` with its render interface before asking `WinRT` for the
//! active format. `GetForDeviceId` can succeed with an `MMDevice` ID and report Off
//! even when that endpoint is running Atmos.
use std::collections::BTreeMap;
use windows::Media::Audio::{
    ISpatialAudioDeviceConfigurationStatics, ISpatialAudioFormatSubtypeStatics,
    ISpatialAudioFormatSubtypeStatics2, SpatialAudioDeviceConfiguration, SpatialAudioFormatSubtype,
};
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CM_Get_Device_Interface_List_SizeW,
    CM_Get_Device_Interface_ListW, CM_Get_Device_Interface_PropertyW, CR_BUFFER_SMALL, CR_SUCCESS,
};
use windows::Win32::Devices::Properties::{DEVPROP_TYPE_STRING, DEVPROPTYPE};
use windows::Win32::Foundation::DEVPROPKEY;
use windows::Win32::Media::Audio::{DEVINTERFACE_AUDIO_RENDER, IMMDevice, PKEY_AudioEndpoint_GUID};
use windows::Win32::System::Com::STGM_READ;
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};
use windows::core::{HRESULT, HSTRING, Interface, PCWSTR, Type, factory};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActiveSpatialFormat {
    Off,
    WindowsSonic,
    DolbyAtmosHeadphones,
    DtsHeadphoneX,
    Other(String),
}
impl ActiveSpatialFormat {
    #[must_use]
    pub fn label(&self) -> &str {
        match self {
            Self::Off => "Spatial sound off",
            Self::WindowsSonic => "Windows Sonic",
            Self::DolbyAtmosHeadphones => "Dolby Atmos for Headphones",
            Self::DtsHeadphoneX => "DTS Headphone:X",
            Self::Other(name) => name,
        }
    }
}

fn guid_key(value: &str) -> String {
    value.trim().trim_matches(['{', '}']).to_ascii_lowercase()
}

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        // Balanced on the same catalog thread, including successful S_FALSE.
        unsafe { RoUninitialize() };
    }
}

pub(super) struct FormatProbe {
    paths: BTreeMap<String, Option<HSTRING>>,
    subtypes: BTreeMap<String, ActiveSpatialFormat>,
    config_factory: ISpatialAudioDeviceConfigurationStatics,
    // COM handles above must be released before RoUninitialize.
    _apartment: Apartment,
}
impl FormatProbe {
    pub(super) fn new() -> Result<Self, String> {
        unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.map_err(|e| e.to_string())?;
        let apartment = Apartment;
        let mut paths = BTreeMap::new();
        let interfaces = render_interfaces()?;
        for path in interfaces.split(|c| *c == 0).take_while(|s| !s.is_empty()) {
            let path = HSTRING::from_wide(path);
            if let Some(key) = interface_guid(&path) {
                // An ambiguous match is never evidence that spatial sound is off.
                paths
                    .entry(key)
                    .and_modify(|v| *v = None)
                    .or_insert(Some(path));
            }
        }
        // windows-rs 0.62's projected static methods cache an agile factory
        // for the process. The catalog can be the last initialized apartment.
        // Acquire our own references for each scan so nothing is reused after
        // Windows unloads the spatial-format server between scans.
        let config_factory =
            factory::<SpatialAudioDeviceConfiguration, ISpatialAudioDeviceConfigurationStatics>()
                .map_err(|e| e.to_string())?;
        let format_factory =
            factory::<SpatialAudioFormatSubtype, ISpatialAudioFormatSubtypeStatics>()
                .map_err(|e| e.to_string())?;
        Ok(Self {
            paths,
            subtypes: format_names(&format_factory),
            config_factory,
            _apartment: apartment,
        })
    }

    pub(super) fn read(&self, device: &IMMDevice) -> Result<ActiveSpatialFormat, String> {
        let store = unsafe { device.OpenPropertyStore(STGM_READ) }.map_err(|e| e.to_string())?;
        let key = unsafe { store.GetValue(&PKEY_AudioEndpoint_GUID) }.map_err(|e| e.to_string())?;
        let path = self
            .paths
            .get(&guid_key(&key.to_string()))
            .and_then(Option::as_ref)
            .ok_or("No unique Windows render interface for this endpoint")?;
        let mut raw = std::ptr::null_mut();
        // SAFETY: the factory lives in this apartment. WinRT borrows the path's
        // HSTRING handle for the call and returns an owned configuration interface.
        let config = unsafe {
            (self.config_factory.vtable().GetForDeviceId)(
                self.config_factory.as_raw(),
                std::mem::transmute_copy(path),
                &raw mut raw,
            )
            .and_then(|| SpatialAudioDeviceConfiguration::from_abi(raw))
        }
        .map_err(|e| e.to_string())?;
        if !config
            .IsSpatialAudioSupported()
            .map_err(|e| e.to_string())?
        {
            return Err("Spatial audio unavailable on this interface".into());
        }
        let active = config
            .ActiveSpatialAudioFormat()
            .map_err(|e| e.to_string())?;
        classify(&active.to_string(), &self.subtypes)
    }
}

fn format_names(
    factory: &ISpatialAudioFormatSubtypeStatics,
) -> BTreeMap<String, ActiveSpatialFormat> {
    use ActiveSpatialFormat::{DolbyAtmosHeadphones, DtsHeadphoneX, Other, WindowsSonic};
    let v = factory.vtable();
    let mut names: BTreeMap<_, _> = [
        (v.WindowsSonic, WindowsSonic),
        (v.DolbyAtmosForHeadphones, DolbyAtmosHeadphones),
        (v.DTSHeadphoneX, DtsHeadphoneX),
        (
            v.DolbyAtmosForHomeTheater,
            Other("Dolby Atmos for Home Theater".into()),
        ),
        (
            v.DolbyAtmosForSpeakers,
            Other("Dolby Atmos for Speakers".into()),
        ),
        (v.DTSXUltra, Other("DTS:X Ultra".into())),
    ]
    .into_iter()
    .filter_map(|(get, name)| {
        // SAFETY: every getter belongs to this factory's statics interface.
        Some((unsafe { subtype_id(factory, get) }?, name))
    })
    .collect();
    if let Ok(extra) = factory.cast::<ISpatialAudioFormatSubtypeStatics2>()
        // SAFETY: the optional getter is called on its own statics v2 interface.
        && let Some(id) = unsafe { subtype_id(&extra, extra.vtable().DTSXForHomeTheater) }
    {
        names.insert(id, Other("DTS:X for Home Theater".into()));
    }
    names
}

unsafe fn subtype_id<I: Interface>(
    factory: &I,
    get: unsafe extern "system" fn(*mut std::ffi::c_void, *mut *mut std::ffi::c_void) -> HRESULT,
) -> Option<String> {
    let mut value = HSTRING::new();
    // SAFETY: the caller matches the getter to its interface. HSTRING is a
    // transparent owning handle, empty before the getter transfers its result.
    unsafe { get(factory.as_raw(), (&raw mut value).cast()).ok() }.ok()?;
    Some(guid_key(&value.to_string()))
}

fn classify(
    value: &str,
    subtypes: &BTreeMap<String, ActiveSpatialFormat>,
) -> Result<ActiveSpatialFormat, String> {
    let key = guid_key(value);
    match key.as_str() {
        "" => Err("Windows returned no active format identifier".into()),
        "00000000-0000-0000-0000-000000000000" => Ok(ActiveSpatialFormat::Off),
        _ => Ok(subtypes
            .get(&key)
            .cloned()
            .unwrap_or_else(|| ActiveSpatialFormat::Other(value.into()))),
    }
}

fn render_interfaces() -> Result<Vec<u16>, String> {
    let flags = CM_GET_DEVICE_INTERFACE_LIST_PRESENT;
    loop {
        let mut len = 0;
        let status = unsafe {
            CM_Get_Device_Interface_List_SizeW(
                &raw mut len,
                &DEVINTERFACE_AUDIO_RENDER,
                PCWSTR::null(),
                flags,
            )
        };
        if status != CR_SUCCESS {
            return Err(format!(
                "Reading Windows render interface count: {status:?}"
            ));
        }
        let mut buffer = vec![0; len as usize];
        let status = unsafe {
            CM_Get_Device_Interface_ListW(
                &DEVINTERFACE_AUDIO_RENDER,
                PCWSTR::null(),
                &mut buffer,
                flags,
            )
        };
        if status == CR_SUCCESS {
            return Ok(buffer);
        }
        if status != CR_BUFFER_SMALL {
            return Err(format!("Listing Windows render interfaces: {status:?}"));
        }
        // An interface arrived between the size query and the read.
    }
}

fn interface_guid(path: &HSTRING) -> Option<String> {
    const KEY: DEVPROPKEY = DEVPROPKEY {
        fmtid: PKEY_AudioEndpoint_GUID.fmtid,
        pid: PKEY_AudioEndpoint_GUID.pid,
    };
    // A braced GUID, followed by its UTF-16 terminator.
    let mut buffer = [0u16; 39];
    let mut bytes = u32::try_from(size_of_val(&buffer)).ok()?;
    let mut kind = DEVPROPTYPE::default();
    let status = unsafe {
        CM_Get_Device_Interface_PropertyW(
            path,
            &KEY,
            &raw mut kind,
            Some(buffer.as_mut_ptr().cast()),
            &raw mut bytes,
            0,
        )
    };
    if status != CR_SUCCESS || kind != DEVPROP_TYPE_STRING {
        return None;
    }
    let end = buffer.iter().position(|u| *u == 0)?;
    let key = guid_key(&String::from_utf16(&buffer[..end]).ok()?);
    (!key.is_empty()).then_some(key)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_successful_null_guid_means_off() {
        let known = BTreeMap::from([("abcd".to_owned(), ActiveSpatialFormat::WindowsSonic)]);
        assert_eq!(
            classify("{ABCD}", &known),
            Ok(ActiveSpatialFormat::WindowsSonic)
        );
        assert_eq!(
            classify("{00000000-0000-0000-0000-000000000000}", &known),
            Ok(ActiveSpatialFormat::Off)
        );
        assert!(matches!(
            classify("other", &known),
            Ok(ActiveSpatialFormat::Other(_))
        ));
        assert!(classify("", &known).is_err());
    }
}
