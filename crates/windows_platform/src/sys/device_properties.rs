//! What Windows knows of an audio endpoint's hardware, from its property store.

use windows::Win32::Devices::Properties::DEVPKEY_Device_ContainerId;
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::IMMDevice;
use windows::Win32::System::Com::STGM_READ;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Variant::VT_CLSID;

/// The container id of an endpoint: the same for everything in one physical box, and so also for
/// everything built into the computer. `None` if it has none.
pub(crate) fn container_id(endpoint: &IMMDevice) -> Option<u128> {
    let key = PROPERTYKEY {
        fmtid: DEVPKEY_Device_ContainerId.fmtid,
        pid: DEVPKEY_Device_ContainerId.pid,
    };
    // SAFETY: the endpoint is a live interface, and reading its properties has no precondition.
    let store = unsafe { endpoint.OpenPropertyStore(STGM_READ) }.ok()?;
    // SAFETY: the store is a live interface, and `key` is a valid key for the length of the call.
    let value = unsafe { store.GetValue(&key) }.ok()?;
    guid(&value).filter(|&id| id != 0)
}

/// The GUID in `value`; `None` if it holds something else. `value` frees it when dropped.
fn guid(value: &PROPVARIANT) -> Option<u128> {
    // SAFETY: the type tag is valid to read in every variant, as each starts with it.
    let inner = unsafe { &value.Anonymous.Anonymous };
    if inner.vt != VT_CLSID {
        return None;
    }
    // SAFETY: the tag says that this is the field set, a pointer to a GUID.
    let pointer = unsafe { inner.Anonymous.puuid };
    // SAFETY: it is null or points to a GUID that `value` owns, and which is copied here while
    // `value` is borrowed.
    unsafe { pointer.as_ref() }.map(|guid| guid.to_u128())
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Com::CoTaskMemAlloc;
    use windows::core::GUID;

    #[test]
    fn test_guid_reads_a_guid_and_nothing_else() {
        assert_eq!(guid(&PROPVARIANT::default()), None);
        assert_eq!(guid(&PROPVARIANT::from("{not a GUID}")), None);
        assert_eq!(guid(&PROPVARIANT::from(7_u32)), None);
        let id = GUID::from_u128(0x8c7ed206_3f8a_4827_b3ab_ae9e1faefc6c);
        let mut value = PROPVARIANT::default();
        // SAFETY: an empty variant is given the tag and the pointer that go together. The memory is
        // of a GUID's size, from the allocator the variant frees it with.
        unsafe {
            let memory = CoTaskMemAlloc(size_of::<GUID>()).cast::<GUID>();
            assert!(!memory.is_null());
            memory.write(id);
            let inner = &mut *value.Anonymous.Anonymous;
            inner.vt = VT_CLSID;
            inner.Anonymous.puuid = memory;
        }
        assert_eq!(guid(&value), Some(id.to_u128()));
        // SAFETY: the variant owns the GUID. A null pointer is a value it may also have.
        unsafe {
            let inner = &mut *value.Anonymous.Anonymous;
            windows::Win32::System::Com::CoTaskMemFree(Some(inner.Anonymous.puuid.cast()));
            inner.Anonymous.puuid = std::ptr::null_mut();
        }
        assert_eq!(guid(&value), None);
    }
}
