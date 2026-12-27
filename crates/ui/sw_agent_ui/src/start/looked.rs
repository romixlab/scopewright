//! What the app found on the other PCs it looked at (AI-32), held once for all windows while the app runs.

use sw_agent::FarPrograms;
#[cfg(not(target_arch = "wasm32"))]
use sw_agent::HOSTS_MAX;

/// How the look at another PC stands.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(target_arch = "wasm32", expect(dead_code, reason = "a browser looks at no PC"))]
pub(super) enum Look {
    /// It runs.
    Runs,
    /// The programs that PC has.
    Has(FarPrograms),
    /// The look did not get in: `ssh` would ask something, which it does in the tile.
    Asks,
    /// It says nothing of the programs, and why.
    Unknown(String),
}

/// The looks so far, by the host as `ssh` takes it, the last one last.
#[derive(Debug, Default)]
pub(super) struct Looks(Vec<(String, Look)>);

impl Looks {
    /// How the look at `host` stands; `None` before the first.
    pub(super) fn of(&self, host: &str) -> Option<&Look> {
        self.0.iter().find(|(of, _)| of == host).map(|(_, look)| look)
    }

    /// Notes that a look at `host` runs, unless one was made or any runs: there is one at a time. Whether it may begin.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn begin(&mut self, host: &str) -> bool {
        let may = self.of(host).is_none() && self.0.iter().all(|(_, look)| *look != Look::Runs);
        if may {
            self.keep(host, Look::Runs);
        }
        may
    }

    /// Keeps `look` as what is known of `host`; past [HOSTS_MAX] the first goes.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn keep(&mut self, host: &str, look: Look) {
        self.forget(host);
        self.0.push((host.to_owned(), look));
        let over = self.0.len().saturating_sub(HOSTS_MAX);
        self.0.drain(..over);
    }

    /// Forgets what is known of `host`, so that it is looked at again.
    pub(super) fn forget(&mut self, host: &str) {
        self.0.retain(|(of, _)| of != host);
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::{Look, Looks};
    use sw_agent::HOSTS_MAX;

    #[test]
    fn one_look_runs_at_a_time_and_its_answer_stays() {
        let mut looks = Looks::default();
        assert!(looks.begin("build"));
        assert!(!looks.begin("build") && !looks.begin("lab"), "one runs");
        looks.keep("build", Look::Asks);
        assert!(!looks.begin("build"), "its answer is kept");
        assert!(looks.begin("lab"));
        looks.keep("lab", Look::Unknown("no answer".to_owned()));
        looks.forget("build");
        assert!(looks.begin("build"), "the person asked for another look");
    }

    #[test]
    fn past_the_most_hosts_the_first_look_goes() {
        let mut looks = Looks::default();
        for host in 0..=HOSTS_MAX {
            looks.keep(&host.to_string(), Look::Asks);
        }
        assert_eq!((looks.of("0"), looks.of("1")), (None, Some(&Look::Asks)));
    }
}
