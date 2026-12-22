use super::*;
use soroban_sdk::{
    testutils::{Address as _, Ledger as _},
    token, Address, Env,
};

struct Fixture {
    env: Env,
    owner: Address,
    agent: Address,
    vendor: Address,
    stranger: Address,
    token: token::Client<'static>,
    guard: DrainLockClient<'static>,
}

// Policy: per-tx cap 100, period cap 250 per 100 ledgers. Vault: 1_000.
fn setup() -> Fixture {
    let env = Env::default();
    env.mock_all_auths();
    let owner = Address::generate(&env);
    let agent = Address::generate(&env);
    let vendor = Address::generate(&env);
    let stranger = Address::generate(&env);

    let sac = env.register_stellar_asset_contract_v2(owner.clone());
    let token_addr = sac.address();
    let token_admin = token::StellarAssetClient::new(&env, &token_addr);
    let token = token::Client::new(&env, &token_addr);
    token_admin.mint(&owner, &10_000);

    let guard_id = env.register(
        DrainLock,
        (owner.clone(), agent.clone(), token_addr.clone(), 100i128, 250i128, 100u32),
    );
    let guard = DrainLockClient::new(&env, &guard_id);
    guard.deposit(&owner, &1_000);
    guard.set_allowlist(&vendor, &true);

    Fixture { env, owner, agent, vendor, stranger, token, guard }
}

#[test]
fn allowed_spend_moves_funds_and_reports_budget() {
    let f = setup();
    let left = f.guard.spend(&f.vendor, &40);
    assert_eq!(left, 210);
    assert_eq!(f.token.balance(&f.vendor), 40);
    assert_eq!(f.guard.vault_balance(), 960);
    assert_eq!(f.guard.budget_left(), 210);
}

#[test]
fn over_per_tx_cap_blocked() {
    let f = setup();
    assert_eq!(
        f.guard.try_spend(&f.vendor, &101),
        Err(Ok(Error::OverPerTxCap))
    );
    assert_eq!(f.token.balance(&f.vendor), 0);
}

#[test]
fn exactly_per_tx_cap_allowed() {
    let f = setup();
    assert_eq!(f.guard.spend(&f.vendor, &100), 150);
}

#[test]
fn over_period_cap_blocked() {
    let f = setup();
    f.guard.spend(&f.vendor, &100);
    f.guard.spend(&f.vendor, &100);
    // 200/250 spent; another 100 would exceed the period cap.
    assert_eq!(
        f.guard.try_spend(&f.vendor, &100),
        Err(Ok(Error::OverPeriodCap))
    );
    // But exactly the remaining 50 still fits.
    assert_eq!(f.guard.spend(&f.vendor, &50), 0);
    assert_eq!(
        f.guard.try_spend(&f.vendor, &1),
        Err(Ok(Error::OverPeriodCap))
    );
}

#[test]
fn non_allowlisted_blocked() {
    let f = setup();
    assert_eq!(
        f.guard.try_spend(&f.stranger, &10),
        Err(Ok(Error::NotAllowlisted))
    );
}

#[test]
fn allowlist_removal_blocks_again() {
    let f = setup();
    f.guard.spend(&f.vendor, &10);
    f.guard.set_allowlist(&f.vendor, &false);
    assert_eq!(
        f.guard.try_spend(&f.vendor, &10),
        Err(Ok(Error::NotAllowlisted))
    );
}

#[test]
fn paused_blocks_and_unpause_restores() {
    let f = setup();
    f.guard.pause();
    assert_eq!(f.guard.try_spend(&f.vendor, &10), Err(Ok(Error::Paused)));
    f.guard.unpause();
    assert_eq!(f.guard.spend(&f.vendor, &10), 240);
}

#[test]
fn revoke_blocks_agent_and_sweeps_vault() {
    let f = setup();
    f.guard.spend(&f.vendor, &100);
    let swept = f.guard.revoke();
    assert_eq!(swept, 900);
    assert_eq!(f.guard.vault_balance(), 0);
    assert_eq!(f.token.balance(&f.owner), 9_900);
    assert_eq!(f.guard.try_spend(&f.vendor, &10), Err(Ok(Error::Revoked)));
}

#[test]
fn rotate_agent_after_revoke_restores_spending() {
    let f = setup();
    f.guard.revoke();
    let new_agent = Address::generate(&f.env);
    f.guard.rotate_agent(&new_agent);
    f.guard.deposit(&f.owner, &500);
    assert_eq!(f.guard.spend(&f.vendor, &25), 225);
    let (_, agent_now, ..) = f.guard.policy();
    assert_eq!(agent_now, new_agent);
}

#[test]
fn window_reset_restores_period_budget() {
    let f = setup();
    f.guard.spend(&f.vendor, &100);
    f.guard.spend(&f.vendor, &100);
    f.guard.spend(&f.vendor, &50);
    assert_eq!(f.guard.budget_left(), 0);
    // Advance past the 100-ledger window.
    let seq = f.env.ledger().sequence();
    f.env.ledger().with_mut(|li| li.sequence_number = seq + 100);
    assert_eq!(f.guard.budget_left(), 250);
    assert_eq!(f.guard.spend(&f.vendor, &100), 150);
}

#[test]
fn window_not_reset_early() {
    let f = setup();
    f.guard.spend(&f.vendor, &100);
    let seq = f.env.ledger().sequence();
    f.env.ledger().with_mut(|li| li.sequence_number = seq + 99);
    assert_eq!(f.guard.budget_left(), 150);
}

#[test]
fn zero_and_negative_amounts_blocked() {
    let f = setup();
    assert_eq!(
        f.guard.try_spend(&f.vendor, &0),
        Err(Ok(Error::InvalidAmount))
    );
    assert_eq!(
        f.guard.try_spend(&f.vendor, &-5),
        Err(Ok(Error::InvalidAmount))
    );
    assert_eq!(
        f.guard.try_deposit(&f.owner, &0),
        Err(Ok(Error::InvalidAmount))
    );
}

#[test]
fn insufficient_vault_blocked() {
    let f = setup();
    f.guard.revoke(); // sweeps everything out
    f.guard.rotate_agent(&f.agent.clone());
    assert_eq!(
        f.guard.try_spend(&f.vendor, &10),
        Err(Ok(Error::InsufficientVault))
    );
}

#[test]
fn set_caps_takes_effect_immediately() {
    let f = setup();
    f.guard.set_caps(&10, &20, &100);
    assert_eq!(
        f.guard.try_spend(&f.vendor, &11),
        Err(Ok(Error::OverPerTxCap))
    );
    assert_eq!(f.guard.spend(&f.vendor, &10), 10);
    assert_eq!(
        f.guard.try_set_caps(&0, &20, &100),
        Err(Ok(Error::InvalidCap))
    );
}

#[test]
fn policy_view_reflects_state() {
    let f = setup();
    f.guard.pause();
    let (owner, agent, per_tx, period, ledgers, paused, revoked) = f.guard.policy();
    assert_eq!(owner, f.owner);
    assert_eq!(agent, f.agent);
    assert_eq!((per_tx, period, ledgers), (100, 250, 100));
    assert!(paused);
    assert!(!revoked);
    assert!(f.guard.is_allowlisted(&f.vendor));
    assert!(!f.guard.is_allowlisted(&f.stranger));
}

#[test]
fn spend_requires_agent_auth() {
    // No mock_all_auths: the stored agent must actually sign.
    let env = Env::default();
    let owner = Address::generate(&env);
    let agent = Address::generate(&env);
    let vendor = Address::generate(&env);
    let sac = env.register_stellar_asset_contract_v2(owner.clone());
    let guard_id = env.register(
        DrainLock,
        (owner, agent, sac.address(), 100i128, 250i128, 100u32),
    );
    let guard = DrainLockClient::new(&env, &guard_id);
    assert!(guard.try_spend(&vendor, &10).is_err());
}


#[test]
fn sliding_window_blocks_boundary_burst() {
    // Fixed-window flaw: spend the full cap at the end of a window,
    // then again at the start of the next. Sliding window must block.
    let f = setup();
    let seq = f.env.ledger().sequence();
    f.env.ledger().with_mut(|li| li.sequence_number = seq + 99);
    f.guard.spend(&f.vendor, &100);
    f.guard.spend(&f.vendor, &100);
    f.guard.spend(&f.vendor, &50);
    assert_eq!(f.guard.budget_left(), 0);
    // Cross what would have been the fixed-window boundary.
    f.env.ledger().with_mut(|li| li.sequence_number = seq + 101);
    assert_eq!(f.guard.budget_left(), 0);
    assert_eq!(
        f.guard.try_spend(&f.vendor, &1),
        Err(Ok(Error::OverPeriodCap))
    );
}

#[test]
fn sliding_window_partial_expiry_frees_only_aged_spends() {
    let f = setup();
    let seq = f.env.ledger().sequence();
    f.guard.spend(&f.vendor, &100); // at seq
    f.env.ledger().with_mut(|li| li.sequence_number = seq + 50);
    f.guard.spend(&f.vendor, &100); // at seq+50
    assert_eq!(f.guard.budget_left(), 50);
    // At seq+100 only the first spend has aged out.
    f.env.ledger().with_mut(|li| li.sequence_number = seq + 100);
    assert_eq!(f.guard.budget_left(), 150);
    assert_eq!(f.guard.spend(&f.vendor, &100), 50);
    // At seq+150 the second spend ages out too.
    f.env.ledger().with_mut(|li| li.sequence_number = seq + 150);
    assert_eq!(f.guard.budget_left(), 150);
}

#[test]
fn same_ledger_spends_merge_and_expire_together() {
    let f = setup();
    f.guard.spend(&f.vendor, &40);
    f.guard.spend(&f.vendor, &60);
    assert_eq!(f.guard.budget_left(), 150);
    let seq = f.env.ledger().sequence();
    f.env.ledger().with_mut(|li| li.sequence_number = seq + 100);
    assert_eq!(f.guard.budget_left(), 250);
}
