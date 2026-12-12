//! 音声メモの録音・再生。
//!
//! Windows 標準の MCI（winmm.dll）だけを使い、追加ライブラリを入れない。
//! マイクが無い環境では録音に失敗するので、その場合は音声ファイルの添付で代替する。

use std::path::Path;

#[derive(Debug)]
pub struct AudioError(pub String);

impl std::fmt::Display for AudioError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

const ALIAS: &str = "tenken_rec";

#[cfg(windows)]
mod sys {
    use std::ffi::c_void;

    #[link(name = "winmm")]
    unsafe extern "system" {
        pub fn mciSendStringW(command: *const u16, ret: *mut u16, ret_len: u32, hwnd: *mut c_void) -> u32;
        pub fn mciGetErrorStringW(err: u32, text: *mut u16, len: u32) -> i32;
        pub fn PlaySoundW(sound: *const u16, hmod: *mut c_void, flags: u32) -> i32;
    }

    pub const SND_ASYNC: u32 = 0x0001;
    pub const SND_PURGE: u32 = 0x0040;
    pub const SND_FILENAME: u32 = 0x0002_0000;

    pub fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn from_wide(buf: &[u16]) -> String {
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(&buf[..end])
    }
}

#[cfg(windows)]
fn mci(command: &str) -> Result<String, AudioError> {
    let cmd = sys::wide(command);
    let mut buf = [0u16; 512];
    // SAFETY: どちらのバッファも呼び出しの間有効で、長さは実サイズ以下を渡している。
    let code = unsafe { sys::mciSendStringW(cmd.as_ptr(), buf.as_mut_ptr(), 511, std::ptr::null_mut()) };
    if code != 0 {
        let mut err = [0u16; 512];
        // SAFETY: 同上
        unsafe { sys::mciGetErrorStringW(code, err.as_mut_ptr(), 511) };
        let text = sys::from_wide(&err);
        return Err(AudioError(if text.is_empty() { format!("MCIエラー ({code})") } else { text }));
    }
    Ok(sys::from_wide(&buf))
}

#[cfg(not(windows))]
fn mci(_command: &str) -> Result<String, AudioError> {
    Err(AudioError("録音・再生はWindowsでのみ利用できます".into()))
}

/// 1本ずつ録音する。同時に複数は扱わない。
#[derive(Default)]
pub struct Recorder {
    pub recording: bool,
}

impl Recorder {
    pub fn start(&mut self) -> Result<(), AudioError> {
        if self.recording {
            return Ok(());
        }
        let result = (|| {
            mci(&format!("open new type waveaudio alias {ALIAS}"))?;
            // 音声メモなので音質より容量を優先する
            mci(&format!("set {ALIAS} bitspersample 16 channels 1 samplespersec 22050"))?;
            mci(&format!("record {ALIAS}"))
        })();
        if let Err(e) = result {
            close_quietly();
            return Err(e);
        }
        self.recording = true;
        Ok(())
    }

    pub fn stop(&mut self, out_path: &Path) -> Result<(), AudioError> {
        if !self.recording {
            return Err(AudioError("録音していません".into()));
        }
        if let Some(parent) = out_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let result = mci(&format!("stop {ALIAS}"))
            .and_then(|_| mci(&format!("save {ALIAS} \"{}\"", out_path.display())));
        close_quietly();
        self.recording = false;
        result.map(|_| ())
    }

    pub fn cancel(&mut self) {
        if self.recording {
            close_quietly();
            self.recording = false;
        }
    }
}

fn close_quietly() {
    let _ = mci(&format!("close {ALIAS}"));
}

/// WAV を再生する。非同期なので画面が固まらない。
pub fn play(path: &Path) -> Result<(), AudioError> {
    if !path.exists() {
        return Err(AudioError(format!("ファイルがありません: {}", path.display())));
    }
    let is_wav = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("wav"));
    if !is_wav {
        return Err(AudioError("再生できるのは .wav のみです".into()));
    }
    #[cfg(windows)]
    {
        let p = sys::wide(&path.display().to_string());
        // SAFETY: p は呼び出しの間有効な NUL 終端文字列
        let ok = unsafe { sys::PlaySoundW(p.as_ptr(), std::ptr::null_mut(), sys::SND_FILENAME | sys::SND_ASYNC) };
        if ok == 0 {
            return Err(AudioError("再生できませんでした".into()));
        }
        Ok(())
    }
    #[cfg(not(windows))]
    Err(AudioError("再生はWindowsでのみ利用できます".into()))
}

pub fn stop_playing() {
    #[cfg(windows)]
    // SAFETY: NULL を渡すと再生中の音を止めるだけ
    unsafe {
        sys::PlaySoundW(std::ptr::null(), std::ptr::null_mut(), sys::SND_PURGE);
    }
}

/// 録音が使えそうか（実際にマイクがあるかは録音してみるまで分からない）。
pub fn is_available() -> bool {
    cfg!(windows)
}
