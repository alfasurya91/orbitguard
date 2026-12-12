//! OrbitGuard — spending guardrails for AI agents on Stellar.
//!
//! An owner funds a vault and gives an AI agent a hard budget:
//! a per-transaction cap, a per-period (fixed ledger window) cap,
//! a recipient allowlist, and instant pause / revoke. The agent key
//! is separate from the owner key: a compromised or runaway agent can
//! never spend more than the policy allows, and can never touch the
//! policy itself.

#![no_std]

use soroban_sdk::{
    contract, contracterror, contractimpl, contracttype, symbol_short, token, Address, Env,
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
    WindowStart,
    SpentInWindow,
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

#[contract]
pub struct OrbitGuard;

#[contractimpl]
impl OrbitGuard {
    /// Deploy-time policy. `period_ledgers` is the fixed budget window
    /// length in ledgers (~5s each on Stellar; 17_280 ≈ 1 day).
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
        s.set(&DataKey::WindowStart, &env.ledger().sequence());
        s.set(&DataKey::SpentInWindow, &0i128);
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
        env.events()
            .publish((symbol_short!("deposit"), from), amount);
        Ok(())
    }

    /// The agent pays `to`. Every guard is checked before any transfer:
    /// not paused, not revoked, recipient allowlisted, per-tx cap,
    /// period cap, vault balance. Auth is the stored agent address, so
    /// only the agent key can spend — and only inside the policy.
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
        // Fixed window: reset once the window has fully elapsed.
        let period_ledgers: u32 = s.get(&DataKey::PeriodLedgers).unwrap();
        let mut window_start: u32 = s.get(&DataKey::WindowStart).unwrap();
        let mut spent: i128 = s.get(&DataKey::SpentInWindow).unwrap();
        let now = env.ledger().sequence();
        if now >= window_start.saturating_add(period_ledgers) {
            window_start = now;
            spent = 0;
        }
        let period_cap: i128 = s.get(&DataKey::PeriodCap).unwrap();
        if spent + amount > period_cap {
            return Err(Error::OverPeriodCap);
        }
        let token = Self::token(&env);
        if token.balance(&env.current_contract_address()) < amount {
            return Err(Error::InsufficientVault);
        }
        token.transfer(&env.current_contract_address(), &to, &amount);
        spent += amount;
        s.set(&DataKey::WindowStart, &window_start);
        s.set(&DataKey::SpentInWindow, &spent);
        let left = period_cap - spent;
        env.events()
            .publish((symbol_short!("spend"), to), (amount, left));
        Ok(left)
    }

    // ---- owner-only policy controls ----

    pub fn set_allowlist(env: Env, addr: Address, allowed: bool) {
        Self::owner(&env).require_auth();
        env.storage()
            .instance()
            .set(&DataKey::Allow(addr.clone()), &allowed);
        env.events()
            .publish((symbol_short!("allow"), addr), allowed);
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
        env.events().publish((symbol_short!("paused"),), true);
    }

    pub fn unpause(env: Env) {
        Self::owner(&env).require_auth();
        env.storage().instance().set(&DataKey::Paused, &false);
        env.events().publish((symbol_short!("paused"),), false);
    }

    /// Kill switch: agent can never spend again (until rotated), and the
    /// whole vault sweeps back to the owner in the same transaction.
    pub fn revoke(env: Env) -> i128 {
        let owner = Self::owner(&env);
        owner.require_auth();
        env.storage().instance().set(&DataKey::Revoked, &true);
        let token = Self::token(&env);
        let bal = token.balance(&env.current_contract_address());
        if bal > 0 {
            token.transfer(&env.current_contract_address(), &owner, &bal);
        }
        env.events().publish((symbol_short!("revoked"),), bal);
        bal
    }

    /// Install a fresh agent key after a revoke (or proactively).
    /// Clears the revoked flag; pause state is left as-is.
    pub fn rotate_agent(env: Env, new_agent: Address) {
        Self::owner(&env).require_auth();
        let s = env.storage().instance();
        s.set(&DataKey::Agent, &new_agent);
        s.set(&DataKey::Revoked, &false);
        env.events()
            .publish((symbol_short!("rotated"), new_agent), true);
    }

    // ---- views ----

    pub fn is_allowlisted(env: Env, addr: Address) -> bool {
        env.storage()
            .instance()
            .get(&DataKey::Allow(addr))
            .unwrap_or(false)
    }

    /// Remaining period budget right now (window expiry accounted for).
    pub fn budget_left(env: Env) -> i128 {
        let s = env.storage().instance();
        let period_cap: i128 = s.get(&DataKey::PeriodCap).unwrap();
        let period_ledgers: u32 = s.get(&DataKey::PeriodLedgers).unwrap();
        let window_start: u32 = s.get(&DataKey::WindowStart).unwrap();
        if env.ledger().sequence() >= window_start.saturating_add(period_ledgers) {
            return period_cap;
        }
        let spent: i128 = s.get(&DataKey::SpentInWindow).unwrap();
        period_cap - spent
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
