//! Windows printer selection and GDI page submission. Call only from the
//! interactive app in response to the Print action.

use super::{Page, Result};
use std::{io, mem::size_of, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::GlobalFree,
    Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, COLORONCOLOR, DIB_RGB_COLORS, DeleteDC, GDI_ERROR,
        GetDeviceCaps, HDC, LOGPIXELSX, LOGPIXELSY, PHYSICALHEIGHT, PHYSICALOFFSETX,
        PHYSICALOFFSETY, PHYSICALWIDTH, SRCCOPY, SetStretchBltMode, StretchDIBits,
    },
    Storage::Xps::{AbortDoc, DOCINFOW, EndDoc, EndPage, StartDocW, StartPage},
    UI::{
        ColorSystem::{ICM_OFF, SetICMMode},
        Controls::Dialogs::{
            CommDlgExtendedError, PD_NOPAGENUMS, PD_NOSELECTION, PD_RETURNDC,
            PD_USEDEVMODECOPIESANDCOLLATE, PRINTDLGW, PrintDlgW,
        },
    },
};

struct PrintDialog(PRINTDLGW);

impl Drop for PrintDialog {
    fn drop(&mut self) {
        unsafe {
            if !self.0.hDC.is_null() {
                DeleteDC(self.0.hDC);
            }
            for handle in [self.0.hDevMode, self.0.hDevNames] {
                if !handle.is_null() {
                    GlobalFree(handle);
                }
            }
        }
    }
}

/// Windows supplies the installed printer list and driver settings through its
/// common print dialog. Cancel leaves the spooler untouched.
pub(crate) fn print_dialog(page: &Page, color_managed: bool) -> Result<bool> {
    let mut dialog = PrintDialog(PRINTDLGW {
        lStructSize: size_of::<PRINTDLGW>() as u32,
        Flags: PD_RETURNDC | PD_NOSELECTION | PD_NOPAGENUMS | PD_USEDEVMODECOPIESANDCOLLATE,
        nCopies: 1,
        ..Default::default()
    });
    if unsafe { PrintDlgW(&mut dialog.0) } == 0 {
        let error = unsafe { CommDlgExtendedError() };
        return if error == 0 {
            Ok(false)
        } else {
            Err(format!("Windows print dialog failed ({error:#x})").into())
        };
    }
    let dc = dialog.0.hDC;
    if dc == null_mut() {
        return Err("No Windows printer device context was returned".into());
    }
    submit(dc, page, color_managed)?;
    Ok(true)
}

fn submit(dc: HDC, page: &Page, color_managed: bool) -> Result<()> {
    let [w, h] = page.dimensions.map(|n| n as i32);
    let caps = |index| unsafe { GetDeviceCaps(dc, index as i32) };
    let [dx, dy] = [caps(LOGPIXELSX), caps(LOGPIXELSY)];
    if dx <= 0 || dy <= 0 {
        return Err("The Windows driver did not report its printer resolution".into());
    }
    let mm = [
        f64::from(caps(PHYSICALWIDTH)) / f64::from(dx) * 25.4,
        f64::from(caps(PHYSICALHEIGHT)) / f64::from(dy) * 25.4,
    ];
    if mm
        .into_iter()
        .zip(page.millimetres)
        .any(|(actual, expected)| (actual - f64::from(expected)).abs() > 2.0)
    {
        return Err(
            "Choose the matching paper size and orientation in Windows printer properties".into(),
        );
    }
    let raster_extent =
        |n, dpi| (f64::from(n) * f64::from(dpi) / f64::from(page.dpi)).round() as i32;
    let mut dib = Vec::new();
    dib.try_reserve_exact(w as usize * h as usize * 4)?;
    for rgb in page.pixels.chunks_exact(3) {
        dib.extend_from_slice(&[rgb[2], rgb[1], rgb[0], 0]);
    }
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    };
    let title: Vec<u16> = "LUMINEXIS Print\0".encode_utf16().collect();
    let doc = DOCINFOW {
        cbSize: size_of::<DOCINFOW>() as i32,
        lpszDocName: title.as_ptr(),
        ..Default::default()
    };
    unsafe {
        if color_managed && SetICMMode(dc, ICM_OFF) == 0 {
            return Err("The Windows driver could not disable GDI colour matching".into());
        }
        SetStretchBltMode(dc, COLORONCOLOR);
        if StartDocW(dc, &doc) <= 0 {
            return Err(io::Error::last_os_error().into());
        }
        if StartPage(dc) > 0 {
            let copied = StretchDIBits(
                dc,
                -caps(PHYSICALOFFSETX),
                -caps(PHYSICALOFFSETY),
                raster_extent(w, dx),
                raster_extent(h, dy),
                0,
                0,
                w,
                h,
                dib.as_ptr().cast(),
                &info,
                DIB_RGB_COLORS,
                SRCCOPY,
            );
            if copied != 0 && copied != GDI_ERROR as i32 && EndPage(dc) > 0 && EndDoc(dc) > 0 {
                return Ok(());
            }
        }
        let error = io::Error::last_os_error();
        AbortDoc(dc);
        Err(error.into())
    }
}
