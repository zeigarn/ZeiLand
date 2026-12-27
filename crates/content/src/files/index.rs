// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! The index of Windows Search, asked in its own SQL through OLE DB.
use std::{mem::offset_of, path::PathBuf, ptr::null_mut, time::SystemTime};

use windows::{
    Win32::{
        Foundation::E_FAIL,
        System::{
            Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
            Search::*,
        },
    },
    core::{GUID, HSTRING, Interface, Result, w},
};

use crate::sys::{from_filetime, text};

const DBGUID_DEFAULT: GUID = GUID::from_u128(0xc8b521fb_5cf3_11ce_ade5_00aa0044773d);
const DBPROPSET_ROWSET: GUID = GUID::from_u128(0xc8b522be_5cf3_11ce_ade5_00aa0044773d);

/// What every query asks for, in the order of `Buffer`.
pub const COLUMNS: &str = "System.ItemUrl, System.DateModified, System.Size, System.FileAttributes";

#[derive(Clone, Debug, PartialEq)]
pub struct Row { pub path: PathBuf, pub modified: Option<SystemTime>, pub size: u64, pub folder: bool }

/// One row the way OLE DB fills it in.
#[repr(C)]
struct Buffer { url: [u16; 1024], modified: u64, size: u64, attributes: u32, status: [u32; 4] }

/// A session with the index, for one thread.
pub struct Index { session: IDBCreateCommand }

impl Index {
    pub fn open() -> Result<Index> {
        unsafe {
            let starter: IDataInitialize = CoCreateInstance(&MSDAINITIALIZE, None, CLSCTX_INPROC_SERVER)?;
            let mut source = None;
            starter.GetDataSource(None, CLSCTX_INPROC_SERVER.0, w!("provider=Search.CollatorDSO;EXTENDED PROPERTIES=\"Application=Windows\""), &IDBInitialize::IID, &mut source)?;
            let source: IDBInitialize = source.ok_or(E_FAIL)?.cast()?;
            source.Initialize()?;
            Ok(Index { session: source.cast::<IDBCreateSession>()?.CreateSession(None, &IDBCreateCommand::IID)?.cast()? })
        }
    }

    /// Hands over row after row until there are no more or `each` has enough.
    pub fn ask(&self, sql: &str, mut each: impl FnMut(Row) -> bool) -> Result<()> {
        unsafe {
            let command: ICommandText = self.session.CreateCommand(None, &ICommandText::IID)?.cast()?;
            command.SetCommandText(&DBGUID_DEFAULT, &HSTRING::from(sql))?;
            impatient(&command);
            let mut rows = None;
            command.Execute(None, &IRowset::IID, None, None, Some(&mut rows))?;
            let rows: IRowset = rows.ok_or(E_FAIL)?.cast()?;
            let binder: IAccessor = rows.cast()?;
            let bindings = [
                column(1, offset_of!(Buffer, url), size_of::<[u16; 1024]>(), DBTYPE_WSTR.0),
                column(2, offset_of!(Buffer, modified), 8, DBTYPE_FILETIME.0),
                column(3, offset_of!(Buffer, size), 8, DBTYPE_UI8.0),
                column(4, offset_of!(Buffer, attributes), 4, DBTYPE_UI4.0),
            ];
            let mut accessor = HACCESSOR::default();
            binder.CreateAccessor(DBACCESSOR_ROWDATA.0 as u32, bindings.len(), bindings.as_ptr(), 0, &mut accessor, None)?;
            let mut buffer: Box<Buffer> = Box::new(std::mem::zeroed());
            let mut handles = [0usize; 32];
            let mut more = true;
            while more {
                // The provider fills in our array; it is left the way it was when there is nothing more.
                let mut n = 0;
                let mut place = [handles.as_mut_ptr(); 1];
                let got = (rows.vtable().GetNextRows)(rows.as_raw(), 0, 0, handles.len() as isize, &mut n, place.as_mut_ptr());
                if got.is_err() || n == 0 { break; }
                more = got != DB_S_ENDOFROWSET;
                for row in &handles[..n] {
                    if rows.GetData(*row, accessor, (&raw mut *buffer).cast()).is_err() { continue; }
                    if let Some(row) = buffer.row() && !each(row) { more = false; break; }
                }
                let _ = rows.ReleaseRows(n, handles.as_ptr(), std::ptr::null(), null_mut(), null_mut());
            }
            let _ = binder.ReleaseAccessor(accessor, None);
            Ok(())
        }
    }
}

/// An index that does not answer must not hold a search for the half minute that is usual here.
unsafe fn impatient(command: &ICommandText) {
    unsafe {
        let mut wish = DBPROP { dwPropertyID: DBPROP_COMMANDTIMEOUT.0 as u32, dwOptions: DBPROPOPTIONS_OPTIONAL.0 as u32, vValue: 3i32.into(), ..Default::default() };
        let set = DBPROPSET { rgProperties: &mut wish, cProperties: 1, guidPropertySet: DBPROPSET_ROWSET };
        if let Ok(c) = command.cast::<ICommandProperties>() { let _ = c.SetProperties(&[set]); }
    }
}

fn column(n: usize, at: usize, size: usize, kind: i32) -> DBBINDING {
    DBBINDING {
        iOrdinal: n, obValue: at, obStatus: offset_of!(Buffer, status) + (n - 1) * 4, dwPart: (DBPART_VALUE.0 | DBPART_STATUS.0) as u32,
        dwMemOwner: DBMEMOWNER_CLIENTOWNED.0 as u32, eParamIO: DBPARAMIO_NOTPARAM.0 as u32, cbMaxLen: size, wType: kind as u16, ..Default::default()
    }
}

impl Buffer {
    fn row(&self) -> Option<Row> {
        let ok = |i: usize| self.status[i] == DBSTATUS_S_OK.0 as u32;
        if !ok(0) { return None; } // none, or longer than any path worth showing
        let path = path_of(&text(&self.url))?;
        Some(Row {
            path, modified: if ok(1) { from_filetime(self.modified) } else { None },
            size: if ok(2) { self.size } else { 0 }, folder: ok(3) && self.attributes & 0x10 != 0,
        })
    }
}

/// "file:C:/Users/…" as a path. The index keeps names as they are, so nothing is to be decoded.
fn path_of(url: &str) -> Option<PathBuf> {
    let rest = url.strip_prefix("file:")?;
    let rest = rest.strip_prefix("///").unwrap_or(rest);
    (!rest.is_empty()).then(|| PathBuf::from(rest.replace('/', "\\")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        assert_eq!(path_of("file:C:/Users/a/%41 ş.txt").unwrap(), PathBuf::from(r"C:\Users\a\%41 ş.txt"));
        assert_eq!(path_of("file:///D:/x").unwrap(), PathBuf::from(r"D:\x"));
        assert!(path_of("mapi://x").is_none() && path_of("file:").is_none());
    }
}
