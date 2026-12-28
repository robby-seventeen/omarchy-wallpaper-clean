#![forbid(unsafe_code)]

use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use omarchy_wallpaper_clean::{CleanError, MAX_FILE_BYTES, clean};

/// Linux's value on x86 and ARM.
const O_NONBLOCK: i32 = 0o4000;

enum Failure {
    Io(String),
    Image(CleanError),
}

fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let [input, output] = args.as_slice() else {
        eprintln!("Usage: omarchy-wallpaper-clean IN OUT");
        return ExitCode::from(1);
    };
    // A decoder bug that panics is reported as a bad image, without a backtrace.
    std::panic::set_hook(Box::new(|_| {}));
    let result = std::panic::catch_unwind(|| run(Path::new(input), Path::new(output)))
        .unwrap_or_else(|_| Err(Failure::Image(CleanError::Invalid("the decoder failed".into()))));
    let (code, message) = match result {
        Ok(()) => return ExitCode::SUCCESS,
        Err(Failure::Io(message)) => (1, message),
        Err(Failure::Image(error)) => (
            match error {
                CleanError::Unsupported => 2,
                CleanError::Invalid(_) => 3,
                CleanError::TooLarge(_) => 4,
            },
            error.to_string(),
        ),
    };
    // A decoder may quote the file, which must not send a terminal control codes.
    let message: String = message.chars().filter(|c| !c.is_control()).collect();
    eprintln!("omarchy-wallpaper-clean: {message}");
    ExitCode::from(code)
}

fn run(input: &Path, output: &Path) -> Result<(), Failure> {
    let data = read(input)?;
    let png = clean(&data).map_err(Failure::Image)?;
    write_atomically(output, &png)
        .map_err(|error| Failure::Io(format!("cannot write the copy: {error}")))
}

fn read(path: &Path) -> Result<Vec<u8>, Failure> {
    let io_error = |error: io::Error| Failure::Io(format!("cannot read the image: {error}"));
    // Opening a FIFO would otherwise wait for a writer.
    let file =
        OpenOptions::new().read(true).custom_flags(O_NONBLOCK).open(path).map_err(io_error)?;
    if !file.metadata().map_err(io_error)?.is_file() {
        return Err(Failure::Io("not a regular file".into()));
    }
    let mut data = Vec::new();
    file.take(MAX_FILE_BYTES + 1).read_to_end(&mut data).map_err(io_error)?;
    Ok(data)
}

struct TempFile(PathBuf);

impl Drop for TempFile {
    fn drop(&mut self) {
        // After a successful rename there is nothing left at this path.
        let _ = fs::remove_file(&self.0);
    }
}

fn write_atomically(path: &Path, data: &[u8]) -> io::Result<()> {
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "not a file name"))?;
    let mut temp_name = OsString::from(".");
    temp_name.push(name);
    temp_name.push(format!(".{}.tmp", std::process::id()));
    let temp_path = path.with_file_name(temp_name);
    let mut file = OpenOptions::new().write(true).create_new(true).open(&temp_path)?;
    let temp = TempFile(temp_path);
    file.write_all(data)?;
    file.sync_all()?;
    fs::rename(&temp.0, path)
}
