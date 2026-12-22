//! DrainLock — spending guardrails for AI agents on Stellar.
//!
//! An owner funds a vault and gives an AI agent a hard budget:
//! a per-transaction cap, a sliding-window period cap (exact spend
//! history, pruned as entries age out — no fixed-window boundary
//! burst), a recipient allowlist, and instant pause / revoke.
//! The agent key is separate from the owner key: a compromised or
//! runaway agent can never spend more than the policy allows, and
//! can never touch the policy itself. Revocation is atomic: one
//! owner transaction blocks the agent and sweeps the whole vault
//! home; rotation installs a fresh agent key.

#![no_std]

use soroban_sdk::{
    contract, contracterror, contractevent, contractimpl, contracttype, token, Address, Env, Vec,
};

#[derive(Clone)]
#[contracttype]
pub enum DataKey {
    Owner,
    Agent,
    Token,
    PerTxCap,
    PeriodCap,
    PeriodLedgers,
    /// Exact sliding-window history: (ledger, amount) per spend,
    /// same-ledger spends merged, entries pruned once they are
    /// `period_ledgers` old.
    Spends,
    Paused,
    Revoked,
    Allow(Address),
}

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum Error {
    InvalidAmount = 1,
    InvalidCap = 2,
    Paused = 3,
    Revoked = 4,
    NotAllowlisted = 5,
    OverPerTxCap = 6,
    OverPeriodCap = 7,
    InsufficientVault = 8,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Deposit {
    #[topic]
    pub from: Address,
    pub amount: i128,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Spend {
    #[topic]
    pub to: Address,
    pub amount: i128,
    pub budget_left: i128,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Allow {
    #[topic]
    pub addr: Address,
    pub allowed: bool,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Paused {
    pub paused: bool,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Revoked {
    pub swept: i128,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Rotated {
    #[topic]
    pub new_agent: Address,
}

#[contract]
pub struct DrainLock;

#[contractimpl]
impl DrainLock {
    /// Deploy-time policy. `period_ledgers` is the sliding budget
    /// window length in ledgers (~5s each on Stellar at the target
    /// ledger close; 17_280 ≈ 1 day).
    pub fn __constructor(
        env: Env,
        owner: Address,
        agent: Address,
        token: Address,
        per_tx_cap: i128,
        period_cap: i128,
        period_ledgers: u32,
    ) -> Result<(), Error> {
        if per_tx_cap <= 0 || period_cap <= 0 || period_ledgers == 0 {
            return Err(Error::InvalidCap);
        }
        let s = env.storage().instance();
        s.set(&DataKey::Owner, &owner);
        s.set(&DataKey::Agent, &agent);
        s.set(&DataKey::Token, &token);
        s.set(&DataKey::PerTxCap, &per_tx_cap);
        s.set(&DataKey::PeriodCap, &period_cap);
        s.set(&DataKey::PeriodLedgers, &period_ledgers);
        s.set(&DataKey::Spends, &Vec::<(u32, i128)>::new(&env));
        s.set(&DataKey::Paused, &false);
        s.set(&DataKey::Revoked, &false);
        Ok(())
    }

    /// Fund the vault. Anyone may deposit; only the policy lets money out.
    pub fn deposit(env: Env, from: Address, amount: i128) -> Result<(), Error> {
        from.require_auth();
        if amount <= 0 {
            return Err(Error::InvalidAmount);
        }
        let token = Self::token(&env);
        token.transfer(&from, &env.current_contract_address(), &amount);
        Deposit { from, amount }.publish(&env);
        Ok(())
    }

    /// The agent pays `to`. Every guard is checked before any transfer:
    /// not paused, not revoked, recipient allowlisted, per-tx cap,
    /// sliding-window period cap, vault balance. Auth is the stored
    /// agent address, so only the agent key can spend — and only
    /// inside the policy. Blocked spends are rejected by the contract
    /// before any funds move (typed error; see unit tests).
    pub fn spend(env: Env, to: Address, amount: i128) -> Result<i128, Error> {
        Self::agent(&env).require_auth();
        if amount <= 0 {
            return Err(Error::InvalidAmount);
        }
        let s = env.storage().instance();
        if s.get::<_, bool>(&DataKey::Paused).unwrap_or(false) {
            return Err(Error::Paused);
        }
        if s.get::<_, bool>(&DataKey::Revoked).unwrap_or(false) {
            return Err(Error::Revoked);
        }
        if !Self::is_allowlisted(env.clone(), to.clone()) {
            return Err(Error::NotAllowlisted);
        }
        let per_tx_cap: i128 = s.get(&DataKey::PerTxCap).unwrap();
        if amount > per_tx_cap {
            return Err(Error::OverPerTxCap);
        }
        let period_cap: i128 = s.get(&DataKey::PeriodCap).unwrap();
        let (mut spends, spent) = Self::recent_spends(&env);
        if spent + amount > period_cap {
            return Err(Error::OverPeriodCap);
        }
        let token = Self::token(&env);
        if token.balance(&env.current_contract_address()) < amount {
            return Err(Error::InsufficientVault);
        }
        token.transfer(&env.current_contract_address(), &to, &amount);
        // Record in the sliding window, merging same-ledger spends
        // so history grows by at most one entry per ledger.
        let now = env.ledger().sequence();
        let n = spends.len();
        if n > 0 {
            let (last_ledger, last_amount) = spends.get(n - 1).unwrap();
            if last_ledger == now {
                spends.set(n - 1, (now, last_amount + amount));
            } else {
                spends.push_back((now, amount));
            }
        } else {
            spends.push_back((now, amount));
        }
        s.set(&DataKey::Spends, &spends);
        let left = period_cap - spent - amount;
        Spend {
            to,
            amount,
            budget_left: left,
        }
        .publish(&env);
        Ok(left)
    }

    // ---- owner-only policy controls ----

    pub fn set_allowlist(env: Env, addr: Address, allowed: bool) {
        Self::owner(&env).require_auth();
        env.storage()
            .instance()
            .set(&DataKey::Allow(addr.clone()), &allowed);
        Allow { addr, allowed }.publish(&env);
    }

    pub fn set_caps(
        env: Env,
        per_tx_cap: i128,
        period_cap: i128,
        period_ledgers: u32,
    ) -> Result<(), Error> {
        Self::owner(&env).require_auth();
        if per_tx_cap <= 0 || period_cap <= 0 || period_ledgers == 0 {
            return Err(Error::InvalidCap);
        }
        let s = env.storage().instance();
        s.set(&DataKey::PerTxCap, &per_tx_cap);
        s.set(&DataKey::PeriodCap, &period_cap);
        s.set(&DataKey::PeriodLedgers, &period_ledgers);
        Ok(())
    }

    pub fn pause(env: Env) {
        Self::owner(&env).require_auth();
        env.storage().instance().set(&DataKey::Paused, &true);
        Paused { paused: true }.publish(&env);
    }

    pub fn unpause(env: Env) {
        Self::owner(&env).require_auth();
        env.storage().instance().set(&DataKey::Paused, &false);
        Paused { paused: false }.publish(&env);
    }

    /// Kill switch: the agent is blocked until the owner explicitly
    /// rotates to a new key, and the whole vault sweeps back to the
    /// owner in the same transaction — no two-step window where
    /// funds sit exposed.
    pub fn revoke(env: Env) -> i128 {
        let owner = Self::owner(&env);
        owner.require_auth();
        env.storage().instance().set(&DataKey::Revoked, &true);
        let token = Self::token(&env);
        let bal = token.balance(&env.current_contract_address());
        if bal > 0 {
            token.transfer(&env.current_contract_address(), &owner, &bal);
        }
        Revoked { swept: bal }.publish(&env);
        bal
    }

    /// Install a fresh agent key after a revoke (or proactively).
    /// Clears the revoked flag; pause state is left as-is.
    pub fn rotate_agent(env: Env, new_agent: Address) {
        Self::owner(&env).require_auth();
        let s = env.storage().instance();
        s.set(&DataKey::Agent, &new_agent);
        s.set(&DataKey::Revoked, &false);
        Rotated { new_agent }.publish(&env);
    }

    // ---- views ----

    pub fn is_allowlisted(env: Env, addr: Address) -> bool {
        env.storage()
            .instance()
            .get(&DataKey::Allow(addr))
            .unwrap_or(false)
    }

    /// Remaining sliding-window budget right now: period cap minus
    /// every spend younger than `period_ledgers`.
    pub fn budget_left(env: Env) -> i128 {
        let s = env.storage().instance();
        let period_cap: i128 = s.get(&DataKey::PeriodCap).unwrap();
        let (_, spent) = Self::recent_spends(&env);
        (period_cap - spent).max(0)
    }

    pub fn vault_balance(env: Env) -> i128 {
        Self::token(&env).balance(&env.current_contract_address())
    }

    /// (owner, agent, per_tx_cap, period_cap, period_ledgers, paused, revoked)
    pub fn policy(env: Env) -> (Address, Address, i128, i128, u32, bool, bool) {
        let s = env.storage().instance();
        (
            s.get(&DataKey::Owner).unwrap(),
            s.get(&DataKey::Agent).unwrap(),
            s.get(&DataKey::PerTxCap).unwrap(),
            s.get(&DataKey::PeriodCap).unwrap(),
            s.get(&DataKey::PeriodLedgers).unwrap(),
            s.get(&DataKey::Paused).unwrap_or(false),
            s.get(&DataKey::Revoked).unwrap_or(false),
        )
    }

    /// Spend history pruned to the sliding window, with its total.
    /// An entry counts while its age is < `period_ledgers`, so the
    /// cap holds over every trailing window — an agent cannot spend
    /// a full period cap at the end of one fixed window and another
    /// at the start of the next.
    fn recent_spends(env: &Env) -> (Vec<(u32, i128)>, i128) {
        let s = env.storage().instance();
        let period_ledgers: u32 = s.get(&DataKey::PeriodLedgers).unwrap();
        let now = env.ledger().sequence();
        let stored: Vec<(u32, i128)> = s
            .get(&DataKey::Spends)
            .unwrap_or_else(|| Vec::new(env));
        let mut kept = Vec::new(env);
        let mut spent: i128 = 0;
        for (ledger, amount) in stored.iter() {
            if now.saturating_sub(ledger) < period_ledgers {
                kept.push_back((ledger, amount));
                spent += amount;
            }
        }
        (kept, spent)
    }

    fn owner(env: &Env) -> Address {
        env.storage().instance().get(&DataKey::Owner).unwrap()
    }

    fn agent(env: &Env) -> Address {
        env.storage().instance().get(&DataKey::Agent).unwrap()
    }

    fn token(env: &Env) -> token::Client<'_> {
        let addr: Address = env.storage().instance().get(&DataKey::Token).unwrap();
        token::Client::new(env, &addr)
    }
}

#[cfg(test)]
mod test;
