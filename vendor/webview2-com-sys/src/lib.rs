// Patched for Jiyin: WebView2Loader.dll is resolved at runtime instead of at
// process load time, so the main jiyin.exe never depends on a DLL sitting
// next to it. The embedded host preloads the loader from the component folder.
#![allow(
    non_snake_case,
    non_upper_case_globals,
    non_camel_case_types,
    dead_code,
    clippy::all
)]

#[cfg(windows)]
mod runtime_loader {
    use core::ffi::c_void;

    #[link(name = "kernel32")]
    extern "system" {
        fn GetModuleHandleW(name: *const u16) -> *mut c_void;
        fn LoadLibraryW(name: *const u16) -> *mut c_void;
        fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
    }

    fn wide(s: &str) -> Vec<u16> {
        let mut v: Vec<u16> = s.encode_utf16().collect();
        v.push(0);
        v
    }

    fn module() -> *mut c_void {
        let name = wide("WebView2Loader.dll");
        unsafe {
            let mut h = GetModuleHandleW(name.as_ptr());
            if h.is_null() {
                h = LoadLibraryW(name.as_ptr());
            }
            h
        }
    }

    pub(crate) fn proc(name: &str) -> usize {
        let h = module();
        if h.is_null() {
            return 0;
        }
        let mut n: Vec<u8> = name.as_bytes().to_vec();
        n.push(0);
        unsafe { GetProcAddress(h, n.as_ptr()) as usize }
    }
}

#[cfg(not(windows))]
mod runtime_loader {
    pub(crate) fn proc(_name: &str) -> usize {
        0
    }
}

pub(crate) fn __webview2_proc(name: &str) -> usize {
    runtime_loader::proc(name)
}

pub mod Microsoft {
    pub mod Web {
        pub mod WebView2 {
            pub mod Win32 {
                mod windows_core {
                    macro_rules! link_webview2 {
                        ($library:literal $abi:literal fn $name:ident($($arg:ident : $ty:ty),*) -> $ret:ty) => (
                            #[allow(non_snake_case)]
                            unsafe extern $abi fn $name($($arg: $ty),*) -> $ret {
                                let address = crate::__webview2_proc(stringify!($name));
                                if address == 0 {
                                    return ::windows_core::HRESULT(0x8000_4005u32 as i32);
                                }
                                let function: unsafe extern $abi fn($($ty),*) -> $ret =
                                    unsafe { core::mem::transmute(address) };
                                unsafe { function($($arg),*) }
                            }
                        )
                    }

                    pub(crate) use ::windows_core::*;
                    pub(crate) use link_webview2 as link;
                }

                include!("bindings.rs");
            }
        }
    }
}

pub mod declared_interfaces;

#[cfg(test)]
mod test {
    use windows_core::w;

    use crate::Microsoft::Web::WebView2::Win32::*;

    #[test]
    fn compare_eq() {
        let mut result = 1;
        unsafe { CompareBrowserVersions(w!("1.0.0"), w!("1.0.0"), &mut result) }.unwrap();
        assert_eq!(result, 0);
    }

    #[test]
    fn compare_lt() {
        let mut result = 0;
        unsafe { CompareBrowserVersions(w!("1.0.0"), w!("1.0.1"), &mut result) }.unwrap();
        assert_eq!(result, -1);
    }

    #[test]
    fn compare_gt() {
        let mut result = 0;
        unsafe { CompareBrowserVersions(w!("2.0.0"), w!("1.0.1"), &mut result) }.unwrap();
        assert_eq!(result, 1);
    }
}
