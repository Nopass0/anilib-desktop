//! Bind a journaled trial to the original child and its one-shot proof.
//! This is not a transport loop or an installed-app launcher.

use std::{
    io,
    process::Child,
    time::{Duration, Instant},
};

use crate::{
    readiness::{self, Readiness},
    state_store::{self, LaunchPlan, StateStore},
};

/// Why a supervised attempt failed. Journal errors take precedence: the
/// caller must stop rather than infer that either slot was activated.
#[derive(Debug)]
pub enum Error {
    /// Readiness protocol, frame or monotonic clock failed.
    Readiness(readiness::Error),
    /// The designated child exited before the commit check.
    Exited,
    /// The original process handle could not be checked.
    Process(io::Error),
    /// The journal could not be read or updated safely.
    Journal(state_store::Error),
}

/// A durable trial plan whose proof must come from the intended child.
#[must_use = "cancel the attempt on spawn failure, or recover it on restart"]
pub struct PreparedTrial<'a> {
    store: &'a mut StateStore,
    plan: LaunchPlan,
    proof: Readiness,
    until: Instant,
    observed: Instant,
}

impl<'a> PreparedTrial<'a> {
    /// Before spawn, prepare an OS-random one-shot proof and mark the plan
    /// started in the journal. The trusted caller selects the executable
    /// from [Self::plan] and uses only private inherited endpoints.
    pub fn begin(
        store: &'a mut StateStore,
        start: Instant,
        wait: Duration,
    ) -> Result<Self, Error> {
        let proof = Readiness::new(start, wait).map_err(Error::Readiness)?;
        let until = start
            .checked_add(wait)
            .ok_or(Error::Readiness(readiness::Error::InvalidWindow))?;
        let plan = store.start_trial().map_err(Error::Journal)?;
        Ok(Self {
            store,
            plan,
            proof,
            until,
            observed: start,
        })
    }

    /// Read the exact slot and version selected by the locked journal.
    pub fn plan(&self) -> &LaunchPlan {
        &self.plan
    }

    /// Read the raw challenge solely to write it over the private pipe. Never
    /// put these bytes in arguments, environment, inherited shared state or logs.
    pub fn challenge(&self) -> &[u8; 16] {
        self.proof.challenge()
    }

    /// Bind the original [Child] returned by the trusted spawn operation.
    /// The caller continues to own transport endpoints and the process. This
    /// type does not accept a PID or search for a process by name.
    pub fn bind<'child>(self, child: &'child mut Child) -> BoundTrial<'a, 'child> {
        BoundTrial {
            trial: self,
            child,
            received: false,
            failed: None,
        }
    }

    /// Cancel on spawn failure while preserving the known-good slot.
    pub fn cancel(self) -> Result<(), Error> {
        self.store.rollback().map_err(Error::Journal)
    }
}

/// A trial bound to one original process handle. Dropping without finishing
/// leaves a started record for restart recovery; it does not kill a process.
#[must_use = "finish or cancel; otherwise the journal must be recovered on restart"]
pub struct BoundTrial<'a, 'child> {
    trial: PreparedTrial<'a>,
    child: &'child mut Child,
    received: bool,
    failed: Option<readiness::Error>,
}

impl BoundTrial<'_, '_> {
    /// Add a nonempty chunk from this child's private response endpoint.
    /// A valid full frame is not sufficient to commit until the endpoint ends.
    /// Rejections are sticky, including bytes after the full frame.
    pub fn push(&mut self, now: Instant, bytes: &[u8]) -> Result<(), Error> {
        if let Some(error) = self.failed {
            return Err(Error::Readiness(error));
        }
        let result = if now < self.trial.observed || now >= self.trial.until {
            Err(readiness::Error::Clock)
        } else if bytes.is_empty() || self.received {
            Err(readiness::Error::Response)
        } else {
            self.trial.proof.receive(now, bytes)
        };
        self.trial.observed = now;
        match result {
            Ok(done) => {
                self.received = done;
                Ok(())
            }
            Err(error) => {
                self.failed = Some(error);
                Err(Error::Readiness(error))
            }
        }
    }

    /// Commit only after EOF on the original endpoint, one exact proof before
    /// deadline, and a successful nonblocking liveness check of the bound child.
    ///
    /// A missing, invalid or late proof, exited child, or handle error rolls
    /// back the journal. The caller must separately stop faulty children; this
    /// function neither waits for shutdown nor manages descendant processes.
    /// The check does not promise the child remains alive after committing.
    pub fn finish_at_eof(mut self, now: Instant) -> Result<(), Error> {
        let rejection = if let Some(error) = self.failed {
            Some(Error::Readiness(error))
        } else if now < self.trial.observed || now >= self.trial.until {
            Some(Error::Readiness(readiness::Error::Clock))
        } else if !self.received {
            Some(Error::Readiness(self.trial.proof.eof(now)))
        } else {
            match self.child.try_wait() {
                Ok(None) => None,
                Ok(Some(_)) => Some(Error::Exited),
                Err(error) => Some(Error::Process(error)),
            }
        };
        if let Some(error) = rejection {
            self.trial.store.rollback().map_err(Error::Journal)?;
            return Err(error);
        }
        self.trial
            .store
            .confirm(&self.trial.plan.version)
            .map_err(Error::Journal)
    }

    /// Cancel before EOF, e.g. after platform transport or spawn supervision
    /// failed. This changes no executable or file in either slot.
    pub fn cancel(self) -> Result<(), Error> {
        self.trial.cancel()
    }
}
