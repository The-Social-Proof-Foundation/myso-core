// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0

//! Who authorized each user transaction, and whether that signature would still be accepted once
//! the network requires post-quantum authorization (the rule is the chain's own,
//! `GenericSignature::check_pq_authorization`). Feeds the PQ-readiness metric: an address is ready
//! once it (or one of its address aliases) authorizes with a `pq_ready` signature.

use std::ops::Range;
use std::sync::Arc;

use anyhow::Result;
use async_trait::async_trait;
use diesel::ExpressionMethods;
use diesel::QueryDsl;
use diesel_async::RunQueryDsl;
use myso_indexer_alt_framework::pipeline::Processor;
use myso_indexer_alt_framework::postgres::Connection;
use myso_indexer_alt_framework::postgres::handler::Handler;
use myso_indexer_alt_framework::types::full_checkpoint_content::Checkpoint;
use myso_indexer_alt_schema::schema::tx_signers;
use myso_indexer_alt_schema::transactions::StoredTxSigner;
use myso_types::base_types::MySoAddress;
use myso_types::signature::GenericSignature;
use myso_types::transaction::TransactionDataAPI;

use crate::handlers::cp_sequence_numbers::tx_interval;

pub(crate) struct TxSigners;

/// The signature that authorized each required signer: the one whose own address is the signer,
/// else (an address alias signed) the one in the same position.
fn authorizations(
    signers: &[MySoAddress],
    signatures: &[GenericSignature],
) -> Vec<(MySoAddress, MySoAddress, GenericSignature)> {
    let derived: Vec<Option<MySoAddress>> = signatures
        .iter()
        .map(|sig| MySoAddress::try_from(sig).ok())
        .collect();
    signers
        .iter()
        .enumerate()
        .filter_map(|(i, signer)| {
            let index = derived
                .iter()
                .position(|address| address.as_ref() == Some(signer))
                .or_else(|| (i < signatures.len()).then_some(i))?;
            Some((*signer, derived[index]?, signatures[index].clone()))
        })
        .collect()
}

#[async_trait]
impl Processor for TxSigners {
    const NAME: &'static str = "tx_signers";

    type Value = StoredTxSigner;

    async fn process(&self, checkpoint: &Arc<Checkpoint>) -> Result<Vec<Self::Value>> {
        let Checkpoint {
            transactions,
            summary,
            ..
        } = checkpoint.as_ref();

        let mut values = Vec::new();
        let first_tx = summary.network_total_transactions as usize - transactions.len();

        for (i, tx) in transactions.iter().enumerate() {
            if tx.transaction.is_system_tx() {
                continue;
            }
            let tx_sequence_number = (first_tx + i) as i64;
            let signers: Vec<MySoAddress> = tx.transaction.required_signers().into_iter().collect();
            for (signer, authorizer, sig) in authorizations(&signers, &tx.signatures) {
                values.push(StoredTxSigner {
                    signer: signer.to_vec(),
                    tx_sequence_number,
                    authorizer: authorizer.to_vec(),
                    scheme: sig.as_ref().first().copied().unwrap_or_default() as i16,
                    pq_ready: sig.check_pq_authorization().is_ok(),
                });
            }
        }

        Ok(values)
    }
}

#[async_trait]
impl Handler for TxSigners {
    const MIN_EAGER_ROWS: usize = 100;
    const MAX_PENDING_ROWS: usize = 10000;

    async fn commit<'a>(values: &[Self::Value], conn: &mut Connection<'a>) -> Result<usize> {
        Ok(diesel::insert_into(tx_signers::table)
            .values(values)
            .on_conflict_do_nothing()
            .execute(conn)
            .await?)
    }

    async fn prune<'a>(
        &self,
        from: u64,
        to_exclusive: u64,
        conn: &mut Connection<'a>,
    ) -> Result<usize> {
        let Range {
            start: from_tx,
            end: to_tx,
        } = tx_interval(conn, from..to_exclusive).await?;
        let filter = tx_signers::table
            .filter(tx_signers::tx_sequence_number.between(from_tx as i64, to_tx as i64 - 1));

        Ok(diesel::delete(filter).execute(conn).await?)
    }
}

#[cfg(test)]
mod tests {
    use fastcrypto::traits::KeyPair as _;
    use fastcrypto_pq::mldsa65::MLDSA65KeyPair;
    use myso_types::crypto::{MySoKeyPair, Signature, get_key_pair};
    use myso_types::multisig::{MultiSig, MultiSigPublicKey};
    use shared_crypto::intent::{Intent, IntentMessage, PersonalMessage};

    use super::*;

    fn sign(kp: &MySoKeyPair) -> GenericSignature {
        let msg = IntentMessage::new(
            Intent::personal_message(),
            PersonalMessage { message: b"tx".to_vec() },
        );
        GenericSignature::Signature(Signature::new_secure(&msg, kp))
    }

    fn mldsa() -> MySoKeyPair {
        MySoKeyPair::MLDSA65(MLDSA65KeyPair::generate(&mut rand::thread_rng()))
    }

    fn ed25519() -> MySoKeyPair {
        MySoKeyPair::Ed25519(get_key_pair().1)
    }

    #[tokio::test]
    async fn commits_one_row_per_signer_and_prunes() {
        use myso_indexer_alt_framework::Indexer;
        use myso_indexer_alt_framework::types::test_checkpoint_data_builder::TestCheckpointBuilder;
        use myso_indexer_alt_schema::MIGRATIONS;

        use crate::handlers::cp_sequence_numbers::CpSequenceNumbers;

        let (indexer, _db) = Indexer::new_for_testing(&MIGRATIONS).await;
        let mut conn = indexer.store().connect().await.unwrap();
        let mut builder = TestCheckpointBuilder::new(0);
        for cp in 0..2u8 {
            builder = builder.start_transaction(cp).finish_transaction();
            let mut checkpoint = builder.build_checkpoint();
            // The builder's transactions are unsigned: sign as an ML-DSA-65 alias of the sender.
            let alias = mldsa();
            checkpoint.transactions[0].signatures = vec![sign(&alias)];
            let checkpoint = Arc::new(checkpoint);
            let values = TxSigners.process(&checkpoint).await.unwrap();
            assert_eq!(values.len(), 1);
            assert!(values[0].pq_ready);
            assert_eq!(values[0].scheme, 7);
            assert_eq!(values[0].authorizer, MySoAddress::from(&alias.public()).to_vec());
            TxSigners::commit(&values, &mut conn).await.unwrap();
            let values = CpSequenceNumbers.process(&checkpoint).await.unwrap();
            CpSequenceNumbers::commit(&values, &mut conn).await.unwrap();
        }
        let count = |conn: &mut Connection<'_>| {
            tx_signers::table.select(tx_signers::tx_sequence_number).load::<i64>(conn)
        };
        assert_eq!(count(&mut conn).await.unwrap().len(), 2);
        assert_eq!(TxSigners.prune(0, 1, &mut conn).await.unwrap(), 1);
        assert_eq!(count(&mut conn).await.unwrap(), vec![1]);
    }

    /// `queries/pq_readiness.sql` runs as-is and buckets ready / not_ready / unknown.
    #[tokio::test]
    async fn readiness_query_buckets_addresses() {
        use diesel::QueryableByName;
        use diesel::sql_types::{BigInt, Text};
        use myso_indexer_alt_framework::Indexer;
        use myso_indexer_alt_schema::MIGRATIONS;

        #[derive(QueryableByName, Debug, PartialEq)]
        struct Bucket {
            #[diesel(sql_type = Text)]
            bucket: String,
            #[diesel(sql_type = BigInt)]
            addresses: i64,
        }

        let (indexer, _db) = Indexer::new_for_testing(&MIGRATIONS).await;
        let mut conn = indexer.store().connect().await.unwrap();
        for insert in [
            "INSERT INTO cp_sequence_numbers (cp_sequence_number, tx_lo, epoch) VALUES (0, 0, 0)",
            "INSERT INTO tx_signers (signer, tx_sequence_number, authorizer, scheme, pq_ready) VALUES
                ('\\x0a', 0, '\\x0a', 7, true),
                ('\\x0b', 1, '\\x0b', 0, false),
                ('\\x0c', 2, '\\x0c', 0, false),
                ('\\x0c', 3, '\\x0d', 7, true)",
            "INSERT INTO obj_info (object_id, cp_sequence_number, owner_kind, owner_id) VALUES
                ('\\x01', 0, 1, '\\x0e'),
                ('\\x02', 0, 1, '\\x0b')",
        ] {
            diesel::sql_query(insert).execute(&mut conn).await.unwrap();
        }

        let buckets: Vec<Bucket> = diesel::sql_query(include_str!("../../queries/pq_readiness.sql"))
            .bind::<BigInt, _>(0i64)
            .load(&mut conn)
            .await
            .unwrap();
        let bucket = |name: &str, addresses: i64| Bucket { bucket: name.into(), addresses };
        // 0x0a: own ML-DSA-65 key; 0x0c: classical, then via a PQ alias. 0x0b: classical only.
        // 0x0e: holds an object, never signed.
        assert_eq!(buckets, vec![bucket("not_ready", 1), bucket("ready", 2), bucket("unknown", 1)]);
    }

    #[test]
    fn records_the_scheme_and_pq_readiness_of_each_signer() {
        let (pq, ed) = (mldsa(), ed25519());
        let (pq_addr, ed_addr) = (MySoAddress::from(&pq.public()), MySoAddress::from(&ed.public()));
        // Sponsored: ML-DSA-65 sender, Ed25519 sponsor; signatures in either order.
        let rows = authorizations(&[pq_addr, ed_addr], &[sign(&ed), sign(&pq)]);
        assert_eq!(rows.len(), 2);
        assert_eq!((rows[0].0, rows[0].1), (pq_addr, pq_addr));
        assert!(rows[0].2.check_pq_authorization().is_ok());
        assert_eq!(rows[0].2.as_ref()[0], 0x07);
        assert_eq!((rows[1].0, rows[1].1), (ed_addr, ed_addr));
        assert!(rows[1].2.check_pq_authorization().is_err());
    }

    #[test]
    fn an_alias_signature_is_attributed_to_the_signer_it_authorized() {
        let classical = MySoAddress::from(&ed25519().public());
        let alias = mldsa();
        let rows = authorizations(&[classical], &[sign(&alias)]);
        assert_eq!(rows[0].0, classical);
        assert_eq!(rows[0].1, MySoAddress::from(&alias.public()));
        assert!(rows[0].2.check_pq_authorization().is_ok());
    }

    #[test]
    fn multisig_readiness_follows_pq_weight() {
        let (pq, ed) = (mldsa(), ed25519());
        let committee =
            MultiSigPublicKey::new(vec![ed.public(), pq.public()], vec![1, 1], 1).unwrap();
        let address = MySoAddress::from(&committee);
        let by_pq = GenericSignature::MultiSig(MultiSig::combine(vec![sign(&pq)], committee.clone()).unwrap());
        let by_ed = GenericSignature::MultiSig(MultiSig::combine(vec![sign(&ed)], committee).unwrap());
        assert!(authorizations(&[address], &[by_pq])[0].2.check_pq_authorization().is_ok());
        assert!(authorizations(&[address], &[by_ed])[0].2.check_pq_authorization().is_err());
    }
}
