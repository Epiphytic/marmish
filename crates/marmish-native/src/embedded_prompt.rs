//! Foreground-only input for the embedded credential store.
use crate::{Error, Result};
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::mem::MaybeUninit;
use std::os::fd::{AsRawFd, RawFd};
use std::os::unix::fs::OpenOptionsExt;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use zeroize::Zeroizing;

const LIMIT: usize = 1024;
const INTERRUPTED: Error = Error::Identity("embedded_prompt_interrupted");
const PROMPT_FAILED: Error = Error::Identity("embedded_prompt_failed");
static PROMPT_LOCK: Mutex<()> = Mutex::new(());
static CANCELLED: AtomicBool = AtomicBool::new(false);

/// Call under the profile lease, only for setup or direct foreground startup.
pub(crate) fn read_passphrase(confirm: bool) -> Result<Zeroizing<Vec<u8>>> {
    let _exclusive = PROMPT_LOCK
        .try_lock()
        .map_err(|_| Error::Identity("embedded_prompt_busy"))?;
    let tty = OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(libc::O_NOCTTY | libc::O_NONBLOCK)
        .open("/dev/tty")
        .map_err(|_| Error::Identity("embedded_tty_required"))?;
    if !is_foreground(tty.as_raw_fd()) {
        return Err(Error::Identity("embedded_tty_required"));
    }
    disable_core_dumps()?;
    let _signals = PromptSignals::install()?;
    let mut terminal = HiddenTerminal::new(tty)?;
    let read = (|| {
        let passphrase = terminal.read("Embedded keyring passphrase: ")?;
        if confirm {
            terminal.file.write_all(b"\n").map_err(|_| PROMPT_FAILED)?;
            let confirmation = terminal.read("Confirm embedded keyring passphrase: ")?;
            if *passphrase != *confirmation {
                return Err(Error::Identity("embedded_passphrase_mismatch"));
            }
        }
        Ok(passphrase)
    })();
    let restored = terminal.restore();
    let _ = terminal.file.write_all(b"\n");
    if CANCELLED.load(Ordering::Relaxed) {
        return Err(INTERRUPTED);
    }
    restored?;
    read
}

fn disable_core_dumps() -> Result<()> {
    let zero = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: setrlimit only reads the supplied initialized limits.
    if unsafe { libc::setrlimit(libc::RLIMIT_CORE, &zero) } != 0 {
        return Err(Error::Identity("embedded_core_dump_protection"));
    }
    // A piped Linux core handler can ignore RLIMIT_CORE.
    #[cfg(target_os = "linux")]
    if unsafe { libc::prctl(libc::PR_SET_DUMPABLE, 0, 0, 0, 0) } != 0 {
        return Err(Error::Identity("embedded_core_dump_protection"));
    }
    Ok(())
}

fn is_foreground(fd: RawFd) -> bool {
    // SAFETY: the descriptor belongs to the open controlling terminal.
    unsafe { libc::tcgetpgrp(fd) == libc::getpgrp() }
}

extern "C" fn cancel(_: libc::c_int) {
    CANCELLED.store(true, Ordering::Relaxed);
}

struct PromptSignals(Vec<(libc::c_int, libc::sigaction)>);

impl PromptSignals {
    fn install() -> Result<Self> {
        let mut scope = Self(Vec::new());
        CANCELLED.store(false, Ordering::Relaxed);
        // SAFETY: every platform's sigaction fields are initialized for use
        // with a one-argument handler and no optional flags.
        let mut action: libc::sigaction = unsafe { std::mem::zeroed() };
        action.sa_sigaction = cancel as *const () as usize;
        // SAFETY: sigemptyset initializes the supplied set.
        unsafe { libc::sigemptyset(&mut action.sa_mask) };
        for signal in [
            libc::SIGHUP,
            libc::SIGINT,
            libc::SIGQUIT,
            libc::SIGTERM,
            libc::SIGTSTP,
            libc::SIGTTIN,
            libc::SIGTTOU,
        ] {
            let mut previous = MaybeUninit::uninit();
            // SAFETY: sigaction writes the previous disposition on success.
            if unsafe { libc::sigaction(signal, &action, previous.as_mut_ptr()) } != 0 {
                return Err(PROMPT_FAILED);
            }
            scope.0.push((signal, unsafe { previous.assume_init() }));
        }
        Ok(scope)
    }
}

impl Drop for PromptSignals {
    fn drop(&mut self) {
        for (signal, action) in self.0.iter().rev() {
            // SAFETY: action was obtained from sigaction for this signal.
            unsafe { libc::sigaction(*signal, action, std::ptr::null_mut()) };
        }
    }
}

struct HiddenTerminal {
    file: File,
    saved: libc::termios,
    hidden: bool,
}

impl HiddenTerminal {
    fn new(file: File) -> Result<Self> {
        let mut saved = MaybeUninit::<libc::termios>::uninit();
        // SAFETY: tcgetattr initializes the output on success.
        if unsafe { libc::tcgetattr(file.as_raw_fd(), saved.as_mut_ptr()) } != 0 {
            return Err(PROMPT_FAILED);
        }
        let saved = unsafe { saved.assume_init() };
        let mut hidden = saved;
        hidden.c_lflag &= !(libc::ECHO | libc::ECHONL | libc::ICANON | libc::IEXTEN);
        hidden.c_lflag |= libc::ISIG;
        hidden.c_iflag &= !(libc::IGNCR | libc::INLCR | libc::ISTRIP | libc::IXON);
        hidden.c_iflag |= libc::ICRNL;
        hidden.c_cc[libc::VMIN] = 1;
        hidden.c_cc[libc::VTIME] = 0;
        let mut terminal = Self {
            file,
            saved,
            hidden: false,
        };
        terminal.set_mode(&hidden, false)?;
        terminal.hidden = true;
        Ok(terminal)
    }

    fn set_mode(&self, settings: &libc::termios, restoring: bool) -> Result<()> {
        loop {
            if !restoring {
                self.check_active()?;
            }
            // SAFETY: the file remains open and settings point to a populated
            // termios. Flush input so pending passphrase characters cannot
            // reach a shell after an interrupted read.
            if unsafe { libc::tcsetattr(self.file.as_raw_fd(), libc::TCSAFLUSH, settings) } == 0 {
                return Ok(());
            }
            if io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
                return Err(PROMPT_FAILED);
            }
        }
    }

    fn restore(&mut self) -> Result<()> {
        if !self.hidden {
            return Ok(());
        }
        // Temporarily block SIGTTOU on this thread so restoring attributes
        // can complete even if this process group just lost the foreground.
        // SAFETY: all masks passed to pthread_sigmask are initialized.
        let result = unsafe {
            let mut block = std::mem::zeroed();
            let mut saved = MaybeUninit::uninit();
            libc::sigemptyset(&mut block);
            libc::sigaddset(&mut block, libc::SIGTTOU);
            if libc::pthread_sigmask(libc::SIG_BLOCK, &block, saved.as_mut_ptr()) != 0 {
                return Err(PROMPT_FAILED);
            }
            let result = self.set_mode(&self.saved, true);
            if libc::pthread_sigmask(libc::SIG_SETMASK, saved.as_ptr(), std::ptr::null_mut()) != 0 {
                return Err(PROMPT_FAILED);
            }
            result
        };
        result?;
        self.hidden = false;
        Ok(())
    }

    fn read(&mut self, prompt: &str) -> Result<Zeroizing<Vec<u8>>> {
        self.check_active()?;
        self.file
            .write_all(prompt.as_bytes())
            .map_err(|_| PROMPT_FAILED)?;
        let mut passphrase = Zeroizing::new(Vec::with_capacity(LIMIT));
        let mut byte = Zeroizing::new([0u8]);
        loop {
            self.check_active()?;
            let mut poll = libc::pollfd {
                fd: self.file.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            };
            // SAFETY: poll accesses one valid pollfd for at most 100 ms.
            let ready = unsafe { libc::poll(&mut poll, 1, 100) };
            if ready < 0 && io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
                return Err(PROMPT_FAILED);
            }
            if ready <= 0 {
                continue;
            }
            self.check_active()?;
            match self.file.read(&mut *byte) {
                Ok(0) => return Err(INTERRUPTED),
                Ok(_) => (),
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock
                    ) =>
                {
                    continue;
                }
                Err(_) => return Err(PROMPT_FAILED),
            }
            match byte[0] {
                b'\n' if !passphrase.is_empty() => return Ok(passphrase),
                0x04 => return Err(INTERRUPTED), // Ctrl-D
                0x08 | 0x7f => erase_character(&mut passphrase),
                0x15 => {
                    // Ctrl-U
                    passphrase.fill(0);
                    passphrase.clear();
                }
                b' '..=u8::MAX if passphrase.len() < LIMIT => passphrase.push(byte[0]),
                _ => return Err(Error::Identity("embedded_passphrase_invalid")),
            }
        }
    }

    fn check_active(&self) -> Result<()> {
        if CANCELLED.load(Ordering::Relaxed) || !is_foreground(self.file.as_raw_fd()) {
            return Err(INTERRUPTED);
        }
        Ok(())
    }
}

impl Drop for HiddenTerminal {
    fn drop(&mut self) {
        let _ = self.restore();
    }
}

/// Erase the last character of an ordinary UTF-8 terminal, clearing its bytes.
fn erase_character(bytes: &mut Vec<u8>) {
    while let Some(last) = bytes.last_mut() {
        let continuation = (*last & 0xc0) == 0x80;
        *last = 0;
        bytes.pop();
        if !continuation {
            break;
        }
    }
}
