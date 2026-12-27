//! Starts .NET inside this process with the `hostfxr` library.
//!
//! See <https://learn.microsoft.com/dotnet/core/tutorials/netcore-hosting>.

use std::{
    env::consts::{DLL_PREFIX, DLL_SUFFIX},
    ffi::c_void,
    fs, mem,
    path::{Path, PathBuf},
    ptr,
};

use libloading::Library;

use crate::dotnet;

/// Text for the hosting functions: UTF-16 on Windows, otherwise UTF-8.
#[cfg(windows)]
type Char = u16;
#[cfg(not(windows))]
type Char = u8;

type Handle = *mut c_void;

#[repr(C)]
struct InitializeParameters {
    size: usize,
    host_path: *const Char,
    dotnet_root: *const Char,
}

type InitializeFn =
    unsafe extern "C" fn(*const Char, *const InitializeParameters, *mut Handle) -> i32;
type GetDelegateFn = unsafe extern "C" fn(Handle, i32, *mut *const c_void) -> i32;
type CloseFn = unsafe extern "C" fn(Handle) -> i32;
/// Uses the calling convention `stdcall` on Windows, which `system` stands for.
type LoadFunctionFn = unsafe extern "system" fn(
    *const Char,
    *const Char,
    *const Char,
    *const Char,
    *const c_void,
    *mut *const c_void,
) -> i32;

const LOAD_ASSEMBLY_AND_GET_FUNCTION_POINTER: i32 = 5;
/// Stands for methods with `[UnmanagedCallersOnly]` in place of a delegate type.
const UNMANAGED_CALLERS_ONLY: *const Char = ptr::without_provenance(usize::MAX);

/// Starts .NET and returns a pointer to a static method with
/// `[UnmanagedCallersOnly]`. Call it only once per process.
///
/// `assembly` is a file next to its `runtimeconfig.json`, and `type_name` includes
/// the name of the assembly.
pub fn start(assembly: &Path, type_name: &str, method: &str) -> Result<*const c_void, String> {
    let root = dotnet::find_root().ok_or("the .NET SDK was not found")?;
    let library_path = find_hostfxr(&root).ok_or("the .NET installation has no hostfxr")?;
    // SAFETY: this is the library of the .NET installation; loading it has no
    // effects besides.
    let library = unsafe { Library::new(&library_path) }
        .map_err(|error| format!("could not load {}: {error}", library_path.display()))?;
    // .NET cannot be unloaded, so neither can the library.
    let library = Box::leak(Box::new(library));
    // SAFETY: the types are those in `hostfxr.h`.
    let (initialize, get_delegate, close) = unsafe {
        let name = "hostfxr_initialize_for_runtime_config";
        let initialize = library.get::<InitializeFn>(name.as_bytes());
        let get_delegate = library.get::<GetDelegateFn>(b"hostfxr_get_runtime_delegate");
        let close = library.get::<CloseFn>(b"hostfxr_close");
        match (initialize, get_delegate, close) {
            (Ok(initialize), Ok(get_delegate), Ok(close)) => (*initialize, *get_delegate, *close),
            _ => return Err("this version of hostfxr is not supported".to_owned()),
        }
    };

    let config = text(
        &assembly
            .with_extension("runtimeconfig.json")
            .to_string_lossy(),
    );
    let host_path = text(&dotnet::executable(&root).to_string_lossy());
    let root = text(&root.to_string_lossy());
    let parameters = InitializeParameters {
        size: mem::size_of::<InitializeParameters>(),
        host_path: host_path.as_ptr(),
        dotnet_root: root.as_ptr(),
    };
    let mut handle = ptr::null_mut();
    // SAFETY: all texts end with zero and live until the end of this function.
    let status = unsafe { initialize(config.as_ptr(), &raw const parameters, &raw mut handle) };
    if status < 0 || handle.is_null() {
        return Err(format!(
            "could not start .NET (error {status:#010x}); the engine was built for {}",
            crate::managed::TARGET_FRAMEWORK
        ));
    }

    let mut load = ptr::null();
    // SAFETY: the handle was just created, and is closed once.
    let status = unsafe {
        let status = get_delegate(
            handle,
            LOAD_ASSEMBLY_AND_GET_FUNCTION_POINTER,
            &raw mut load,
        );
        close(handle);
        status
    };
    if status < 0 || load.is_null() {
        return Err(format!("could not start .NET (error {status:#010x})"));
    }
    // SAFETY: this is the type of the requested delegate in `coreclr_delegates.h`.
    let load = unsafe { mem::transmute::<*const c_void, LoadFunctionFn>(load) };

    let assembly = text(&assembly.to_string_lossy());
    let (type_name, method) = (text(type_name), text(method));
    let mut function = ptr::null();
    // SAFETY: as above.
    let status = unsafe {
        load(
            assembly.as_ptr(),
            type_name.as_ptr(),
            method.as_ptr(),
            UNMANAGED_CALLERS_ONLY,
            ptr::null(),
            &raw mut function,
        )
    };
    if status < 0 || function.is_null() {
        return Err(format!(
            "could not load the C# part of the engine (error {status:#010x})"
        ));
    }
    Ok(function)
}

/// The newest version of the library.
fn find_hostfxr(root: &Path) -> Option<PathBuf> {
    let versions = fs::read_dir(root.join("host/fxr")).ok()?;
    versions
        .filter_map(|entry| Some(entry.ok()?.path()))
        .max_by_key(|path| {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let numbers = name.split(['.', '-']).map(|part| part.parse().unwrap_or(0));
            numbers.collect::<Vec<u32>>()
        })
        .map(|path| path.join(format!("{DLL_PREFIX}hostfxr{DLL_SUFFIX}")))
}

/// Text with a zero at the end.
#[cfg(windows)]
fn text(text: &str) -> Vec<Char> {
    text.encode_utf16().chain([0]).collect()
}

#[cfg(not(windows))]
fn text(text: &str) -> Vec<Char> {
    text.bytes().chain([0]).collect()
}
