#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use proptest::prelude::*;
use unifs_storage::{plan_placement, AccountCapacity, AccountSpace};
use unifs_types::{AccountId, AccountStatus};

fn account_id(index: u64) -> AccountId {
    AccountId::parse_str(&format!("00000000-0000-0000-0000-{index:012x}")).expect("account id")
}

fn accounts_strategy() -> impl Strategy<Value = Vec<AccountSpace>> {
    prop::collection::vec((0u64..120, 0u32..4, 0u64..20, 0u64..10), 1..7).prop_map(|rows| {
        rows.into_iter()
            .enumerate()
            .map(|(index, (known, priority, reserved, headroom))| AccountSpace {
                account_id: account_id(index as u64 + 1),
                status: AccountStatus::Active,
                priority,
                capacity: AccountCapacity::Known(known),
                reserved_bytes: reserved,
                headroom_bytes: headroom,
            })
            .collect()
    })
}

proptest! {
    #[test]
    fn placement_parts_cover_the_stored_size_and_respect_free_space(
        size in 0u64..250,
        accounts in accounts_strategy(),
    ) {
        match plan_placement(size, &accounts) {
            Ok(plan) => {
                let total: u64 = plan.parts.iter().map(|part| part.byte_length).sum();
                prop_assert_eq!(total, size);
                if size == 0 {
                    prop_assert!(plan.parts.is_empty());
                } else {
                    prop_assert!(!plan.parts.is_empty());
                }
                let mut offset = 0u64;
                for part in &plan.parts {
                    prop_assert_eq!(part.byte_offset, offset);
                    prop_assert!(part.byte_length > 0);
                    let account = accounts.iter().find(|account| account.account_id == part.account_id).expect("known account");
                    prop_assert!(part.byte_length <= account.available_bytes());
                    offset += part.byte_length;
                }
            }
            Err(_) => {
                let available: u64 = accounts.iter().map(AccountSpace::available_bytes).sum();
                prop_assert!(available < size);
            }
        }
    }

    #[test]
    fn placement_splits_only_when_no_single_account_fits(
        size in 1u64..250,
        accounts in accounts_strategy(),
    ) {
        if let Ok(plan) = plan_placement(size, &accounts) {
            let single = accounts.iter().any(|account| account.available_bytes() >= size);
            if single {
                prop_assert_eq!(plan.parts.len(), 1);
            } else {
                prop_assert!(plan.parts.len() > 1);
            }
        }
    }

    #[test]
    fn placement_is_independent_of_input_order(
        size in 0u64..250,
        mut accounts in accounts_strategy(),
    ) {
        let expected = plan_placement(size, &accounts);
        accounts.reverse();
        let actual = plan_placement(size, &accounts);
        prop_assert_eq!(expected, actual);
    }
}
