//! Questions `muon-runner up` asks on the terminal. Behind a trait, so the
//! setup can be tested with scripted answers.

use std::io::{BufRead, Write};

use anyhow::{Result, bail};

pub trait Ask {
    /// One line, or `default` when the answer is empty.
    fn line(&mut self, question: &str, default: &str) -> Result<String>;
    /// A secret, such as a provider key, without echoing it.
    fn secret(&mut self, question: &str) -> Result<String>;

    fn yes(&mut self, question: &str, default: bool) -> Result<bool> {
        let hint = if default { "Y/n" } else { "y/N" };
        let answer = self.line(&format!("{question} [{hint}]"), "")?;
        Ok(match answer.trim().to_lowercase().as_str() {
            "" => default,
            answer => answer.starts_with('y'),
        })
    }

    /// One of `choices` by number, 1-based; 0 for none when `none` names it.
    fn pick(
        &mut self,
        question: &str,
        choices: &[String],
        none: Option<&str>,
    ) -> Result<Option<usize>> {
        println!("{question}");
        for (i, choice) in choices.iter().enumerate() {
            println!("  {}) {choice}", i + 1);
        }
        if let Some(none) = none {
            println!("  0) {none}");
        }
        loop {
            let answer = self.line("Pick one", "1")?;
            match answer.trim().parse::<usize>() {
                Ok(0) if none.is_some() => return Ok(None),
                Ok(n) if (1..=choices.len()).contains(&n) => return Ok(Some(n - 1)),
                _ => println!("Type a number from the list."),
            }
        }
    }
}

/// The terminal.
pub struct Terminal;

impl Ask for Terminal {
    fn line(&mut self, question: &str, default: &str) -> Result<String> {
        if default.is_empty() {
            print!("{question}: ");
        } else {
            print!("{question} [{default}]: ");
        }
        std::io::stdout().flush()?;
        let mut answer = String::new();
        if std::io::stdin().lock().read_line(&mut answer)? == 0 {
            bail!("No answer: run `muon-runner up --yes` where nobody can type");
        }
        let answer = answer.trim();
        Ok(if answer.is_empty() { default } else { answer }.to_owned())
    }

    fn secret(&mut self, question: &str) -> Result<String> {
        print!("{question}: ");
        std::io::stdout().flush()?;
        let _hidden = Hidden::start();
        let mut answer = String::new();
        std::io::stdin().lock().read_line(&mut answer)?;
        println!();
        Ok(answer.trim().to_owned())
    }
}

/// Echo off on the terminal while it lives, so a key isn't left on screen.
struct Hidden(Option<libc::termios>);

impl Hidden {
    fn start() -> Self {
        // SAFETY: `termios` is plain data that `tcgetattr` fills in; both
        // calls only read or set stdin's terminal attributes.
        unsafe {
            let mut saved: libc::termios = std::mem::zeroed();
            if libc::tcgetattr(libc::STDIN_FILENO, &mut saved) != 0 {
                return Self(None);
            }
            let mut quiet = saved;
            quiet.c_lflag &= !libc::ECHO;
            libc::tcsetattr(libc::STDIN_FILENO, libc::TCSANOW, &quiet);
            Self(Some(saved))
        }
    }
}

impl Drop for Hidden {
    fn drop(&mut self) {
        if let Some(saved) = &self.0 {
            // SAFETY: puts back the attributes `start` read.
            unsafe {
                libc::tcsetattr(libc::STDIN_FILENO, libc::TCSANOW, saved);
            }
        }
    }
}

/// Answers given in advance, for tests.
#[cfg(test)]
pub struct Scripted(pub std::collections::VecDeque<String>);

#[cfg(test)]
impl Scripted {
    pub fn new(answers: &[&str]) -> Self {
        Self(answers.iter().map(|a| (*a).to_owned()).collect())
    }
}

#[cfg(test)]
impl Ask for Scripted {
    fn line(&mut self, _: &str, default: &str) -> Result<String> {
        let answer = self.0.pop_front().unwrap_or_default();
        Ok(if answer.is_empty() {
            default.to_owned()
        } else {
            answer
        })
    }

    fn secret(&mut self, _: &str) -> Result<String> {
        Ok(self.0.pop_front().unwrap_or_default())
    }
}
