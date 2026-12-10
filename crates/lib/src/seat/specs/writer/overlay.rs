use super::{Binding, Outcome, Receipt, Seal, Writer, seal};
use crate::seat::specs::{authority, digest, fold};

impl Writer<'_> {
    pub fn merge(&self, ns: &str, binding: &Binding<'_>) -> Result<Receipt, String> {
        Self::admit(ns, binding.number, binding.generation, binding.version)?;
        if binding.sequence == 0 {
            return Err("spec overlay sequence is empty".into());
        }
        if binding.sequence > 1 {
            let prior = binding.sequence - 1;
            self.overlay(ns, binding.version, prior)?
                .ok_or_else(|| format!("spec overlay {prior} is missing"))?;
        }
        let issue = self.issue(ns, binding.number, binding.generation)?;
        self.record(issue, binding)
    }

    pub fn append(
        &self,
        ns: &str,
        number: u64,
        generation: &str,
        version: &str,
    ) -> Result<Receipt, String> {
        Self::admit(ns, number, generation, version)?;
        let issue = self.issue(ns, number, generation)?;
        let (sequence, tail) = self.tail(ns, version)?;
        let replay = tail.filter(|held| {
            held.issue == Some(number) && held.generation.as_deref() == Some(generation)
        });
        let binding = Binding {
            number,
            generation,
            sequence,
            version,
        };
        match replay {
            Some(held) => self.replay(issue, &binding, held),
            None => self.record(issue, &binding),
        }
    }

    fn admit(ns: &str, number: u64, generation: &str, version: &str) -> Result<(), String> {
        authority::ident(ns)?;
        seal::hex(generation, "spec generation")?;
        fold::version(version)?;
        if number == 0 {
            return Err("spec issue number is empty".into());
        }
        Ok(())
    }

    fn issue(&self, ns: &str, number: u64, generation: &str) -> Result<Seal, String> {
        let key = seal::issue(ns, number, generation);
        let held = Seal::parse(&self.read(&key)?)?;
        if held.kind != "issue" || held.ns != ns {
            return Err("spec issue seal does not match".into());
        }
        if held.issue != Some(number) || held.generation.as_deref() != Some(generation) {
            return Err("spec issue seal does not match".into());
        }
        let archived = self.read(&seal::object(&held.digest))?;
        if digest(&archived) != held.digest || archived.len() as u64 != held.size {
            return Err("spec digest mismatch".into());
        }
        Ok(held)
    }

    fn tail(&self, ns: &str, version: &str) -> Result<(u64, Option<Seal>), String> {
        let mut tail = None;
        for sequence in 1..100_000 {
            let Some(held) = self.overlay(ns, version, sequence)? else {
                return Ok((sequence, tail));
            };
            tail = Some(held);
        }
        Err("spec overlay sequence is exhausted".into())
    }

    fn overlay(&self, ns: &str, version: &str, sequence: u64) -> Result<Option<Seal>, String> {
        let key = seal::overlay(ns, version, sequence);
        let held = match self.control.read(&key)? {
            Outcome::Held(payload) => Seal::parse(&payload.body)?,
            Outcome::Missing => return Ok(None),
            Outcome::Stale => return Err(format!("spec overlay {sequence} is stale")),
        };
        if held.kind != "overlay" || held.ns != ns {
            return Err(format!("spec overlay {sequence} does not match"));
        }
        if held.sequence != Some(sequence) || held.version.as_deref() != Some(version) {
            return Err(format!("spec overlay {sequence} does not match"));
        }
        Ok(Some(held))
    }

    fn record(&self, issue: Seal, binding: &Binding<'_>) -> Result<Receipt, String> {
        let overlay = promote(issue, binding, binding.sequence);
        let receipt = receipt(&overlay, binding, binding.sequence);
        self.put(&receipt.key, &overlay.encode()?, "application/json")?;
        Ok(receipt)
    }

    fn replay(&self, issue: Seal, binding: &Binding<'_>, held: Seal) -> Result<Receipt, String> {
        let sequence = binding.sequence - 1;
        if promote(issue, binding, sequence) != held {
            return Err(format!(
                "spec overlay {sequence} does not match the issue seal"
            ));
        }
        Ok(receipt(&held, binding, sequence))
    }
}

fn promote(mut issue: Seal, binding: &Binding<'_>, sequence: u64) -> Seal {
    issue.kind = "overlay".into();
    issue.sequence = Some(sequence);
    issue.version = Some(binding.version.to_string());
    issue
}

fn receipt(held: &Seal, binding: &Binding<'_>, sequence: u64) -> Receipt {
    Receipt {
        generation: binding.generation.to_string(),
        digest: held.digest.clone(),
        key: seal::overlay(&held.ns, binding.version, sequence),
    }
}
