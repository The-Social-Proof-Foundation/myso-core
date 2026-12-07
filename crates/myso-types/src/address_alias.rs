// Copyright (c) Mysten Labs, Inc.
// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0

use move_core_types::identifier::Identifier;
use move_core_types::language_storage::{StructTag, TypeTag};
use mysten_common::debug_fatal;
use serde::{Deserialize, Serialize};

use crate::base_types::{MySoAddress, ObjectID, SequenceNumber};
use crate::collection_types::VecSet;
use crate::error::{MySoErrorKind, MySoResult};
use crate::object::Owner;
use crate::storage::ObjectStore;
use crate::{MYSO_ADDRESS_ALIAS_STATE_OBJECT_ID, derived_object};
use crate::{MYSO_FRAMEWORK_ADDRESS, id::UID};

// Rust version of the Move myso::authenticator_state::AddressAliases type
#[derive(Debug, Serialize, Deserialize)]
pub struct AddressAliases {
    pub id: UID,
    pub aliases: VecSet<MySoAddress>,
}

pub fn get_address_alias_state_obj_initial_shared_version(
    object_store: &dyn ObjectStore,
) -> MySoResult<Option<SequenceNumber>> {
    Ok(object_store
        .get_object(&MYSO_ADDRESS_ALIAS_STATE_OBJECT_ID)
        .map(|obj| match obj.owner {
            Owner::Shared {
                initial_shared_version,
            } => initial_shared_version,
            _ => unreachable!("Address alias state object must be shared"),
        }))
}

/// The id of `address`'s `AddressAliases` object (derived from the alias state object with
/// `AliasKey(address)`), whether or not it exists yet.
pub fn address_aliases_object_id(address: MySoAddress) -> Result<ObjectID, bcs::Error> {
    let alias_key_type = TypeTag::Struct(Box::new(StructTag {
        address: MYSO_FRAMEWORK_ADDRESS,
        module: Identifier::new("address_alias").unwrap(),
        name: Identifier::new("AliasKey").unwrap(),
        type_params: vec![],
    }));
    let key_bytes = bcs::to_bytes(&address).unwrap();
    derived_object::derive_object_id(
        MySoAddress::from(MYSO_ADDRESS_ALIAS_STATE_OBJECT_ID),
        &alias_key_type,
        &key_bytes,
    )
}

pub fn get_address_aliases_from_store(
    object_store: &dyn ObjectStore,
    address: MySoAddress,
) -> MySoResult<Option<(AddressAliases, SequenceNumber)>> {
    let Ok(address_aliases_id) = address_aliases_object_id(address) else {
        debug_fatal!("failed to compute derived object id for alias state");
        return Err(MySoErrorKind::Unknown(
            "failed to compute derived object id for alias state".to_string(),
        )
        .into());
    };
    let address_aliases = object_store.get_object(&address_aliases_id);

    Ok(address_aliases.map(|obj| {
        let move_obj = obj
            .data
            .try_as_move()
            .expect("AddressAliases object must be a MoveObject");
        let address_aliases: AddressAliases =
            bcs::from_bytes(move_obj.contents()).expect("failed to parse AddressAliases object");
        (address_aliases, obj.version())
    }))
}
