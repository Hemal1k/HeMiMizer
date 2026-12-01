//! Taking a file or folder (with everything in it) from its owner – the files of a Windows image belong to
//! TrustedInstaller: the user becomes the owner and the Administrators get full control, through the security
//! functions of Windows (the same as in HeMiUnlocker; no takeown / icacls processes).

use std::path::Path;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{CloseHandle, ERROR_SUCCESS, HANDLE, LUID, LocalFree};
use windows_sys::Win32::Security::Authorization::{
    ConvertStringSidToSidW, EXPLICIT_ACCESS_W, GRANT_ACCESS, GetNamedSecurityInfoW,
    NO_MULTIPLE_TRUSTEE, SE_FILE_OBJECT, SetEntriesInAclW, SetNamedSecurityInfoW, TRUSTEE_IS_GROUP,
    TRUSTEE_IS_SID, TRUSTEE_W,
};
use windows_sys::Win32::Security::{
    ACL, AdjustTokenPrivileges, DACL_SECURITY_INFORMATION, GetTokenInformation,
    LUID_AND_ATTRIBUTES, LookupPrivilegeValueW, NO_INHERITANCE, OWNER_SECURITY_INFORMATION,
    PSECURITY_DESCRIPTOR, PSID, SE_PRIVILEGE_ENABLED, TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES,
    TOKEN_QUERY, TOKEN_USER, TokenUser,
};
use windows_sys::Win32::Storage::FileSystem::FILE_ALL_ACCESS;
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}
/// The user of this process and the Administrators group, and the privileges to set the owner of anything.
struct Who {
    user: Vec<u8>,
    admins: PSID,
}

impl Who {
    fn new() -> Result<Who, String> {
        // SAFETY: the strings end with a NUL; the out pointers are valid locals; `user` is as large as Windows asked
        // for (and the size passed with it); the token is closed and `admins` is freed in Drop
        unsafe {
            let mut token: HANDLE = null_mut();
            if OpenProcessToken(
                GetCurrentProcess(),
                TOKEN_QUERY | TOKEN_ADJUST_PRIVILEGES,
                &mut token,
            ) == 0
            {
                return Err(os_error(
                    std::io::Error::last_os_error().raw_os_error().unwrap_or(0) as u32,
                ));
            }
            // the owner may be set to anyone (restore) and taken from anyone (take ownership) – administrators have both
            for name in ["SeTakeOwnershipPrivilege", "SeRestorePrivilege"] {
                let mut luid: LUID = std::mem::zeroed();
                if LookupPrivilegeValueW(null(), wide(name).as_ptr(), &mut luid) != 0 {
                    let tp = TOKEN_PRIVILEGES {
                        PrivilegeCount: 1,
                        Privileges: [LUID_AND_ATTRIBUTES {
                            Luid: luid,
                            Attributes: SE_PRIVILEGE_ENABLED,
                        }],
                    };
                    // without it, the owner of what another user owns cannot be changed: the error comes later, per file
                    if AdjustTokenPrivileges(token, 0, &tp, 0, null_mut(), null_mut()) == 0
                        || std::io::Error::last_os_error().raw_os_error() == Some(1300)
                    {
                        crate::sys::log(&format!(
                            "{name} not enabled: {}",
                            std::io::Error::last_os_error()
                        ));
                    }
                }
            }
            let mut size = 0u32;
            GetTokenInformation(token, TokenUser, null_mut(), 0, &mut size);
            let mut user = vec![0u8; size.max(64) as usize];
            let ok = GetTokenInformation(
                token,
                TokenUser,
                user.as_mut_ptr().cast(),
                user.len() as u32,
                &mut size,
            ) != 0;
            CloseHandle(token);
            if !ok {
                return Err(os_error(
                    std::io::Error::last_os_error().raw_os_error().unwrap_or(0) as u32,
                ));
            }
            // the Administrators group by its SID: the same on every language of Windows
            let mut admins: PSID = null_mut();
            if ConvertStringSidToSidW(wide("S-1-5-32-544").as_ptr(), &mut admins) == 0 {
                return Err(os_error(
                    std::io::Error::last_os_error().raw_os_error().unwrap_or(0) as u32,
                ));
            }
            Ok(Who { user, admins })
        }
    }

    fn user_sid(&self) -> PSID {
        // SAFETY: `user` holds the TOKEN_USER that GetTokenInformation wrote (checked in new()); read unaligned, as a
        // Vec<u8> promises no alignment
        unsafe {
            std::ptr::read_unaligned(self.user.as_ptr() as *const TOKEN_USER)
                .User
                .Sid
        }
    }

    /// One file or folder: the user its owner, the Administrators full control added to its permissions.
    fn take_one(&self, path: &Path) -> Result<(), String> {
        let name = wide(&path.display().to_string());
        // SAFETY: `name` ends with a NUL; the SIDs live as long as `self`; `dacl` points into `sd` and is used by
        // SetEntriesInAclW before `sd` is freed; `new_dacl` is freed after its last use
        unsafe {
            let r = SetNamedSecurityInfoW(
                name.as_ptr(),
                SE_FILE_OBJECT,
                OWNER_SECURITY_INFORMATION,
                self.user_sid(),
                null_mut(),
                null(),
                null(),
            );
            if r != ERROR_SUCCESS {
                return Err(os_error(r));
            }
            let mut dacl: *mut ACL = null_mut();
            let mut sd: PSECURITY_DESCRIPTOR = null_mut();
            let r = GetNamedSecurityInfoW(
                name.as_ptr(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                null_mut(),
                null_mut(),
                &mut dacl,
                null_mut(),
                &mut sd,
            );
            if r != ERROR_SUCCESS {
                return Err(os_error(r));
            }
            let entry = EXPLICIT_ACCESS_W {
                grfAccessPermissions: FILE_ALL_ACCESS,
                grfAccessMode: GRANT_ACCESS,
                grfInheritance: NO_INHERITANCE,
                Trustee: TRUSTEE_W {
                    pMultipleTrustee: null_mut(),
                    MultipleTrusteeOperation: NO_MULTIPLE_TRUSTEE,
                    TrusteeForm: TRUSTEE_IS_SID,
                    TrusteeType: TRUSTEE_IS_GROUP,
                    ptstrName: self.admins.cast(),
                },
            };
            let mut new_dacl: *mut ACL = null_mut();
            let r = SetEntriesInAclW(1, &entry, dacl, &mut new_dacl);
            LocalFree(sd);
            if r != ERROR_SUCCESS {
                return Err(os_error(r));
            }
            let r = SetNamedSecurityInfoW(
                name.as_ptr(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                null_mut(),
                null_mut(),
                new_dacl,
                null(),
            );
            LocalFree(new_dacl.cast());
            if r != ERROR_SUCCESS {
                return Err(os_error(r));
            }
        }
        Ok(())
    }

    /// A folder with everything in it (links into other places are not followed); goes on past an item that fails, the
    /// first failure is told.
    fn take_tree(&self, path: &Path, first_error: &mut Option<String>) {
        if let Err(e) = self.take_one(path) {
            first_error.get_or_insert_with(|| {
                format!(
                    "{}: {e}",
                    path.file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| path.display().to_string())
                )
            });
        }
        let is_dir = std::fs::symlink_metadata(path)
            .map(|m| m.is_dir())
            .unwrap_or(false);
        if is_dir && let Ok(entries) = std::fs::read_dir(path) {
            for entry in entries.flatten() {
                self.take_tree(&entry.path(), first_error);
            }
        }
    }
}

impl Drop for Who {
    fn drop(&mut self) {
        // SAFETY: `admins` was allocated by ConvertStringSidToSidW and is freed once, here
        unsafe { LocalFree(self.admins) };
    }
}

fn os_error(code: u32) -> String {
    std::io::Error::from_raw_os_error(code as i32).to_string()
}

/// Takes `path` (a folder with everything in it); what cannot be taken is left as it is.
pub fn take(path: &Path) {
    if let Ok(who) = Who::new() {
        let mut first_error = None;
        who.take_tree(path, &mut first_error);
        if let Some(e) = first_error {
            crate::sys::log(&format!("take {}: {e}", path.display()));
        }
    }
}
