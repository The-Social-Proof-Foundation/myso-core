// Copyright (c) Mysten Labs, Inc.
// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0

use std::io::{Write, stdout};
use std::net::{AddrParseError, IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::num::NonZeroUsize;
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use std::{fs, io};

use crate::external_signer::ExternalKeysCommand;
use anyhow::{Context, anyhow, bail, ensure};
use clap::*;
use colored::Colorize;
use fastcrypto::traits::KeyPair;
use futures::future;
use move_analyzer::analyzer;
use move_command_line_common::files::MOVE_COMPILED_EXTENSION;
use move_compiler::editions::Flavor;
use move_package_alt_compilation::build_config::BuildConfig;
use myso_bridge::config::BridgeCommitteeConfig;
use myso_bridge::metrics::BridgeMetrics;
use myso_bridge::myso_client::MySoBridgeClient;
use myso_bridge::myso_transaction_builder::build_committee_register_transaction;
use myso_config::node::Genesis;
use myso_config::node::LOCAL_REFERENCE_GAS_PRICE;
use myso_config::p2p::SeedPeer;
use myso_config::{
    Config, FULL_NODE_DB_PATH, MYSO_CLIENT_CONFIG, MYSO_FULLNODE_CONFIG, MYSO_NETWORK_CONFIG,
    PersistedConfig, genesis_blob_exists, myso_config_dir,
};
use myso_config::{
    MYSO_BENCHMARK_GENESIS_GAS_KEYSTORE_FILENAME, MYSO_GENESIS_FILENAME, MYSO_KEYSTORE_FILENAME,
};
use myso_faucet::{AppState, FaucetConfig, SimpleFaucet, create_wallet_context, start_faucet};
use myso_futures::service::Service;
use myso_indexer_alt::{config::IndexerConfig, setup_indexer};
use myso_indexer_alt_consistent_store::{
    args::RpcArgs as ConsistentArgs, config::ServiceConfig as ConsistentConfig,
    start_service as start_consistent_store,
};
use myso_indexer_alt_framework::{
    IndexerArgs,
    ingestion::{ClientArgs, ingestion_client::IngestionClientArgs},
};
use myso_indexer_alt_graphql::{
    RpcArgs as GraphQlArgs, args::KvArgs as GraphQlKvArgs, config::RpcConfig as GraphQlConfig,
    start_rpc as start_graphql,
};
use myso_indexer_alt_reader::{
    consistent_reader::ConsistentReaderArgs, fullnode_client::FullnodeArgs,
    system_package_task::SystemPackageTaskArgs,
};
use myso_keys::key_derive::generate_new_key;
use myso_keys::keypair_file::read_key;
use myso_keys::keystore::{AccountKeystore, FileBasedKeystore, Keystore};
use myso_move::summary::PackageSummaryMetadata;
use myso_move::{self, execute_move_command};
use myso_move_build::BuildConfig as MySoBuildConfig;
use myso_package_alt::{MySoFlavor, find_environment};
use myso_pg_db::DbArgs;
use myso_pg_db::ensure_database;
use myso_pg_db::temp::{LocalDatabase, get_available_port};
use myso_protocol_config::Chain;
use myso_replay_2 as SR2;
use myso_rpc_api::Client;
use myso_sdk::myso_client_config::{MySoClientConfig, MySoEnv};
use myso_sdk::wallet_context::WalletContext;
use myso_swarm::memory::Swarm;
use myso_swarm_config::genesis_config::GenesisConfig;
use myso_swarm_config::network_config::NetworkConfig;
use myso_swarm_config::network_config_builder::ConfigBuilder;
use myso_swarm_config::node_config_builder::FullnodeConfigBuilder;
use myso_types::base_types::{MySoAddress, ObjectID};
use myso_types::crypto::{MySoKeyPair, ToFromBytes};
use myso_types::move_package::MovePackage;
use mysten_common::tempdir;
use orderbook_indexer::{
    OrderbookEnv, Package, build_orderbook_indexer, orderbook_api_config_for_local_myso_start,
};
use prometheus::Registry;
use rand::rngs::OsRng;
use serde_json::json;
use std::collections::BTreeMap;
use tokio::time::interval;
use tracing::{info, warn};
use url::Url;

use crate::client_commands::{
    MySoClientCommands, USER_AGENT, check_for_unpublished_deps, load_root_pkg_for_publish_upgrade,
    pkg_tree_shake,
};
use crate::fire_drill::{FireDrill, run_fire_drill};
use crate::genesis_ceremony::{Ceremony, run};
use crate::keytool::KeyToolCommand;
use crate::trace_analysis_commands::AnalyzeTraceCommand;
use crate::validator_commands::MySoValidatorCommand;

const DEFAULT_EPOCH_DURATION_MS: u64 = 60_000;

const DEFAULT_FAUCET_MIST_AMOUNT: u64 = 5_000_000_000; // 5 MySo
const DEFAULT_FAUCET_PORT: u16 = 9123;

const DEFAULT_CONSISTENT_STORE_PORT: u16 = 9124;
const DEFAULT_GRAPHQL_PORT: u16 = 9125;
const DEFAULT_SOCIAL_SERVER_PORT: u16 = 9126;
const DEFAULT_ORDERBOOK_API_PORT: u16 = 9008;
/// Bearer secret accepted by the embedded orderbook admin API (`myso start --with-orderbook`).
/// Send `Authorization: Bearer bearer_admin_token`. Local development only — use env/config in production.
const LOCAL_MYSO_START_ORDERBOOK_ADMIN_TOKEN: &str = "bearer_admin_token";
const DEFAULT_MYDATA_KEY_SERVER_PORT: u16 = 2024;
const DEFAULT_SPOT_ORACLE_PORT: u16 = crate::local_spot_oracle::DEFAULT_SPOT_ORACLE_PORT;
const DEFAULT_POC_API_PORT: u16 = crate::local_poc::DEFAULT_POC_API_PORT;
const DEFAULT_MESSAGING_RELAYER_PORT: u16 = crate::local_messaging::DEFAULT_MESSAGING_RELAYER_PORT;
/// Written into the start config dir after the one-time local client setup succeeds.
/// Absent on a fresh `myso genesis` directory and on every `--force-regenesis` temp dir.
const LOCALNET_INITIALIZED_MARKER: &str = "localnet-initialized";

/// Max connections per embedded Postgres pool when `myso start` runs indexers + APIs on one server.
/// Typical local `max_connections` is 100; several pools must fit under that. Raise Postgres
/// `max_connections` or this value if indexing becomes connection-bound.
const LOCAL_MYSO_START_DB_POOL_SIZE: u32 = 16;

fn local_myso_start_db_args() -> DbArgs {
    DbArgs {
        db_connection_pool_size: LOCAL_MYSO_START_DB_POOL_SIZE,
        ..Default::default()
    }
}

#[derive(Args)]
pub struct RpcArgs {
    /// Start an indexer with a PostgreSQL database.
    ///
    /// Three modes of operation:
    /// - Not specified: No indexer is started (unless --with-graphql is set)
    /// - `--with-indexer`: Create/use a temporary database in the network's configuration directory
    /// - `--with-indexer=<URL>`: Use the provided PostgreSQL database URL
    ///
    /// When providing a database URL, use the = sign: `--with-indexer=postgres://user:pass@host:5432/db`
    #[clap(
        long,
        num_args = 0..=1,
        require_equals = true,
        value_name = "DATABASE_URL"
    )]
    with_indexer: Option<Option<Url>>,

    /// Start a Consistent Store with default host and port: 0.0.0.0:9124. This flag accepts also a
    /// port, a host, or both (e.g., 0.0.0.0:9124).
    ///
    /// When providing a specific value, please use the = sign between the flag and value:
    /// `--with-consistent-store=9124` or `--with-consistent-store=0.0.0.0`, or `--with-consistent-store=0.0.0.0:9124`
    /// The Consistent Store will be automatically enabled when `--with-graphql` is set.
    #[clap(
        long,
        default_missing_value = "0.0.0.0:9124",
        num_args = 0..=1,
        require_equals = true,
        value_name = "CONSISTENT_STORE_HOST_PORT"
    )]
    with_consistent_store: Option<String>,

    /// Start a GraphQL server with default host and port: 0.0.0.0:9125. This flag accepts also a
    /// port, a host, or both (e.g., 0.0.0.0:9125).
    ///
    /// When providing a specific value, please use the = sign between the flag and value:
    /// `--with-graphql=9125` or `--with-graphql=0.0.0.0`, or `--with-graphql=0.0.0.0:9125`
    ///
    /// Note that GraphQL requires a running indexer and consistent store, which will be enabled
    /// by default even if those flags are not set.
    #[clap(
        long,
        default_missing_value = "0.0.0.0:9125",
        num_args = 0..=1,
        require_equals = true,
        value_name = "GRAPHQL_HOST_PORT"
    )]
    with_graphql: Option<String>,

    /// Start the social indexer and social API server. Requires --with-indexer.
    /// - `--with-social-indexer`: Use a social database derived from the main indexer URL
    /// - `--with-social-indexer=<URL>`: Use the provided PostgreSQL database URL for social
    #[clap(
        long,
        num_args = 0..=1,
        require_equals = true,
        value_name = "DATABASE_URL"
    )]
    with_social_indexer: Option<Option<Url>>,

    /// Social API server host and port. Defaults to 0.0.0.0:9126 when --with-social-indexer is set.
    #[clap(
        long,
        default_missing_value = "0.0.0.0:9126",
        num_args = 0..=1,
        require_equals = true,
        value_name = "SOCIAL_SERVER_HOST_PORT"
    )]
    with_social_server: Option<String>,

    /// Start the orderbook indexer and orderbook REST API. Requires --with-indexer.
    /// - `--with-orderbook`: Use an `orderbook` database derived from the main indexer URL
    /// - `--with-orderbook=<URL>`: Use the provided PostgreSQL URL for the orderbook indexer/API
    #[clap(
        long,
        num_args = 0..=1,
        require_equals = true,
        value_name = "DATABASE_URL"
    )]
    with_orderbook: Option<Option<Url>>,

    /// Orderbook REST API listen address. Defaults to 0.0.0.0:9008 when --with-orderbook is set.
    #[clap(
        long,
        default_missing_value = "0.0.0.0:9008",
        num_args = 0..=1,
        require_equals = true,
        value_name = "ORDERBOOK_API_HOST_PORT"
    )]
    with_orderbook_api: Option<String>,
}

impl RpcArgs {
    pub fn for_testing() -> Self {
        Self {
            with_indexer: None,
            with_consistent_store: None,
            with_graphql: None,
            with_social_indexer: None,
            with_social_server: None,
            with_orderbook: None,
            with_orderbook_api: None,
        }
    }
}

#[derive(Parser)]
#[clap(rename_all = "kebab-case")]
pub struct MySoEnvConfig {
    /// Sets the file storing the state of our user accounts (an empty one will be created if missing)
    #[clap(long = "client.config")]
    config: Option<PathBuf>,
    /// The MySo environment to use. This must be present in the current config file.
    #[clap(long = "client.env")]
    env: Option<String>,
    /// Create a new myso config without prompting if none exists
    #[clap(short = 'y', long = "yes")]
    accept_defaults: bool,
}

impl MySoEnvConfig {
    pub fn new(config: Option<PathBuf>, env: Option<String>) -> Self {
        Self {
            config,
            env,
            accept_defaults: false,
        }
    }
}

#[allow(clippy::large_enum_variant)]
#[derive(Parser)]
#[clap(rename_all = "kebab-case")]
pub enum MySoCommand {
    /// Start a local network in two modes: saving state between re-runs and not saving state
    /// between re-runs. Please use (--help) to see the full description.
    ///
    /// By default, myso start will start a local network from the genesis blob that exists in
    /// the MySo config default dir or in the config_dir that was passed. If the default directory
    /// does not exist and the config_dir is not passed, it will generate a new default directory,
    /// generate the genesis blob, and start the network.
    ///
    /// Note that if you want to start an indexer, Postgres DB is required.
    ///
    /// ProtocolConfig parameters can be overridden individually by setting env variables as
    /// follows:
    /// - MYSO_PROTOCOL_CONFIG_OVERRIDE_ENABLE=1
    /// - Then, to configure an override, use the prefix `MYSO_PROTOCOL_CONFIG_OVERRIDE_`
    ///   along with the parameter name. For example, to increase the interval between
    ///   checkpoint creation to >1/s, you might set:
    ///   MYSO_PROTOCOL_CONFIG_OVERRIDE_min_checkpoint_interval_ms=1000
    ///
    /// Note that ProtocolConfig parameters must match between all nodes, or the network
    /// may break. Changing these values outside of local networks is very dangerous.
    #[clap(name = "start", verbatim_doc_comment)]
    Start {
        /// Config directory that will be used to store network config, node db, keystore.
        /// myso genesis -f --with-faucet generates a genesis config that can be used to start this
        /// process. Use with caution as the `-f` flag will overwrite the existing config directory.
        /// We can use any config dir that is generated by the `myso genesis`.
        #[clap(long = "network.config")]
        config_dir: Option<std::path::PathBuf>,

        /// A new genesis is created each time this flag is set, and state is not persisted between
        /// runs. Only use this flag when you want to start the network from scratch every time you
        /// run this command.
        ///
        /// To run with persisted state, do not pass this flag and use the `myso genesis` command
        /// to generate a genesis that can be used to start the network with.
        #[clap(long)]
        force_regenesis: bool,

        /// Start a faucet with default host and port: 0.0.0.0:9123. This flag accepts also a
        /// port, a host, or both (e.g., 0.0.0.0:9123).
        /// When providing a specific value, please use the = sign between the flag and value:
        /// `--with-faucet=6124` or `--with-faucet=0.0.0.0`, or `--with-faucet=0.0.0.0:9123`
        #[clap(
            long,
            default_missing_value = "0.0.0.0:9123",
            num_args = 0..=1,
            require_equals = true,
            value_name = "FAUCET_HOST_PORT",
        )]
        with_faucet: Option<String>,

        /// Start a local MyData key server (external `myso-mydata` binaries required). Uses default
        /// bind address 0.0.0.0:2024 when passed without `=<HOST:PORT>`. Build from myso-mydata:
        /// `cargo build -p key-server -p mydata-cli`. Override repo with `--mydata-repo` or env
        /// `MYSO_MYDATA_REPO`. Calls `key_server::create_and_transfer_v1` on the genesis MyData
        /// system package (`MYDATA_PACKAGE_ID`), writes `network.config/mydata/`, and prints secrets once.
        #[clap(
            long,
            default_missing_value = "0.0.0.0:2024",
            num_args = 0..=1,
            require_equals = true,
            value_name = "MYDATA_KEY_SERVER_HOST_PORT",
        )]
        with_mydata: Option<String>,

        /// Path to the local `myso-mydata` repository (must contain `target/debug|release/key-server`
        /// and `mydata-cli`). Defaults to env `MYSO_MYDATA_REPO` or a sibling `myso-mydata` path.
        #[clap(long, value_name = "PATH")]
        mydata_repo: Option<PathBuf>,

        /// Start the SPoT oracle. Default spot listen `0.0.0.0:8097`.
        /// Requires `--with-social-indexer`. SPoT reads its trusted sources directly.
        #[clap(
            long,
            default_missing_value = "0.0.0.0:8097",
            num_args = 0..=1,
            require_equals = true,
            value_name = "SPOT_ORACLE_HOST_PORT",
        )]
        with_spot: Option<String>,

        /// Start Proof of Creativity via docker compose (includes discovery-worker)
        /// `--profile app` in the sibling `proof-of-creativity` repo. Default API port `8000`.
        /// Override repo with `--poc-repo` or `MYSO_POC_REPO`.
        #[clap(
            long,
            default_missing_value = "0.0.0.0:8000",
            num_args = 0..=1,
            require_equals = true,
            value_name = "POC_API_HOST_PORT",
        )]
        with_poc: Option<String>,

        /// Path to the local `proof-of-creativity` repository (must contain `docker-compose.yml`).
        #[clap(long, value_name = "PATH")]
        poc_repo: Option<PathBuf>,

        /// Start the messaging relayer from sibling `myso-messaging-stack/relayer`.
        /// Default listen `0.0.0.0:3003`. Override repo with `--messaging-repo` or
        /// `MYSO_MESSAGING_REPO`. Uses in-memory storage for local start.
        #[clap(
            long,
            default_missing_value = "0.0.0.0:3003",
            num_args = 0..=1,
            require_equals = true,
            value_name = "MESSAGING_RELAYER_HOST_PORT",
        )]
        with_messaging: Option<String>,

        /// Path to the local `myso-messaging-stack` repository (must contain `relayer/`).
        #[clap(long, value_name = "PATH")]
        messaging_repo: Option<PathBuf>,

        #[clap(flatten)]
        rpc_args: RpcArgs,

        /// Port to start the Fullnode RPC server on. Default port is 9000.
        #[clap(long, default_value = "9000")]
        fullnode_rpc_port: u16,

        /// Set the epoch duration. Can only be used when `--force-regenesis` flag is passed or if
        /// there's no genesis config and one will be auto-generated. When this flag is not set but
        /// `--force-regenesis` is set, the epoch duration will be set to 60 seconds.
        #[clap(long)]
        epoch_duration_ms: Option<u64>,

        /// Make the fullnode dump executed checkpoints as files to this directory. This is
        /// incompatible with --no-full-node.
        ///
        /// If --with-indexer is set, this defaults to a temporary directory.
        #[clap(long, value_name = "DATA_INGESTION_DIR")]
        data_ingestion_dir: Option<PathBuf>,

        /// Start the network without a fullnode
        #[clap(long = "no-full-node")]
        no_full_node: bool,
        /// Set the number of validators in the network. If a genesis was already generated with a
        /// specific number of validators, this will not override it; the user should recreate the
        /// genesis with the desired number of validators.
        #[clap(long)]
        committee_size: Option<usize>,
    },
    #[clap(name = "network")]
    Network {
        #[clap(long = "network.config")]
        config: Option<PathBuf>,
        #[clap(short, long, help = "Dump the public keys of all authorities")]
        dump_addresses: bool,
    },
    /// Bootstrap and initialize a new myso network
    #[clap(name = "genesis")]
    Genesis {
        #[clap(long, help = "Start genesis with a given config file")]
        from_config: Option<PathBuf>,
        #[clap(
            long,
            help = "Build a genesis config, write it to the specified path, and exit"
        )]
        write_config: Option<PathBuf>,
        #[clap(long)]
        working_dir: Option<PathBuf>,
        #[clap(short, long, help = "Forces overwriting existing configuration")]
        force: bool,
        #[clap(long = "epoch-duration-ms")]
        epoch_duration_ms: Option<u64>,
        #[clap(
            long,
            value_name = "ADDR",
            num_args(1..),
            value_delimiter = ',',
            help = "A list of ip addresses to generate a genesis mysotable for benchmarks"
        )]
        benchmark_ips: Option<Vec<String>>,
        #[clap(
            long,
            help = "Creates an extra faucet configuration for myso persisted runs."
        )]
        with_faucet: bool,
        /// Set number of validators in the network.
        #[clap(long)]
        committee_size: Option<usize>,
    },
    GenesisCeremony(Ceremony),
    /// MySo keystore tool.
    #[clap(name = "keytool")]
    KeyTool {
        #[clap(long)]
        keystore_path: Option<PathBuf>,
        ///Return command outputs in json format
        #[clap(long, global = true)]
        json: bool,
        /// Subcommands.
        #[clap(subcommand)]
        cmd: KeyToolCommand,
    },
    /// Manage keys on external signers
    ExternalKeys {
        /// Sets the file storing the state of our user accounts (an empty one will be created if missing)
        #[clap(long)]
        keystore_path: Option<PathBuf>,
        /// Return command outputs in json format
        #[clap(long, global = true)]
        json: bool,
        /// Subcommands.
        #[clap(subcommand)]
        cmd: ExternalKeysCommand,
    },
    /// Client for interacting with the MySo network.
    #[clap(name = "client")]
    Client {
        #[clap(flatten)]
        config: MySoEnvConfig,
        #[clap(subcommand)]
        cmd: Option<MySoClientCommands>,
        /// Return command outputs in json format.
        #[clap(long, global = true)]
        json: bool,
    },
    /// A tool for validators and validator candidates.
    #[clap(name = "validator")]
    Validator {
        /// Sets the file storing the state of our user accounts (an empty one will be created if missing)
        #[clap(flatten)]
        config: MySoEnvConfig,
        #[clap(subcommand)]
        cmd: Option<MySoValidatorCommand>,
        /// Return command outputs in json format.
        #[clap(long, global = true)]
        json: bool,
    },

    /// Tool to build and test Move applications.
    #[clap(name = "move")]
    Move {
        /// Path to a package which the command should be run with respect to.
        #[clap(long = "path", short = 'p', global = true)]
        package_path: Option<PathBuf>,
        #[clap(flatten)]
        config: MySoEnvConfig,
        /// Package build options
        #[clap(flatten)]
        build_config: BuildConfig,
        /// Subcommands.
        #[clap(subcommand)]
        cmd: myso_move::Command,
    },

    /// Command to initialize the bridge committee, usually used when
    /// running local bridge cluster.
    #[clap(name = "bridge-committee-init")]
    BridgeInitialize {
        #[clap(long = "network.config")]
        network_config: Option<PathBuf>,
        #[clap(long = "client.config")]
        client_config: Option<PathBuf>,
        #[clap(long = "bridge_committee.config")]
        bridge_committee_config_path: PathBuf,
    },

    /// Tool for Fire Drill
    FireDrill {
        #[clap(subcommand)]
        fire_drill: FireDrill,
    },

    /// Invoke MySo's move-analyzer via CLI
    #[clap(name = "analyzer", hide = true)]
    Analyzer,

    /// Analyze and/or transform a trace file
    #[clap(name = "analyze-trace")]
    AnalyzeTrace {
        /// The path to the trace file to analyze
        #[arg(long, short)]
        path: PathBuf,

        /// The output directory for any generated artifacts. Defaults `<cur_dir>`
        #[arg(long, short)]
        output_dir: Option<PathBuf>,

        #[clap(subcommand)]
        command: AnalyzeTraceCommand,
    },

    #[clap(name = "replay")]
    ReplayTransaction {
        #[clap(flatten)]
        config: MySoEnvConfig,

        #[command(flatten)]
        replay_config: SR2::ReplayConfigStable,
    },

    /// Generate shell completion scripts for CLI
    #[clap(name = "completion")]
    Completion {
        /// If provided, outputs the completion file for given shell
        #[arg(long = "generate", value_enum)]
        generator: clap_complete::Shell,
    },
}

impl MySoCommand {
    pub async fn execute(self) -> Result<(), anyhow::Error> {
        match self {
            MySoCommand::Network {
                config,
                dump_addresses,
            } => {
                let config_path = config.unwrap_or(myso_config_dir()?.join(MYSO_NETWORK_CONFIG));
                let config: NetworkConfig = PersistedConfig::read(&config_path).map_err(|err| {
                    err.context(format!(
                        "Cannot open MySo network config file at {:?}",
                        config_path
                    ))
                })?;

                if dump_addresses {
                    for validator in config.validator_configs() {
                        println!(
                            "{} - {}",
                            validator.network_address(),
                            validator.protocol_key_pair().public(),
                        );
                    }
                }
                Ok(())
            }
            MySoCommand::Start {
                config_dir,
                force_regenesis,
                with_faucet,
                with_mydata,
                mydata_repo,
                with_spot,
                with_poc,
                poc_repo,
                with_messaging,
                messaging_repo,
                rpc_args,
                fullnode_rpc_port,
                data_ingestion_dir,
                no_full_node,
                epoch_duration_ms,
                committee_size,
            } => {
                start(
                    config_dir.clone(),
                    with_faucet,
                    with_mydata,
                    mydata_repo,
                    with_spot,
                    with_poc,
                    poc_repo,
                    with_messaging,
                    messaging_repo,
                    rpc_args,
                    force_regenesis,
                    epoch_duration_ms,
                    fullnode_rpc_port,
                    data_ingestion_dir,
                    no_full_node,
                    committee_size,
                )
                .await?;

                Ok(())
            }
            MySoCommand::Genesis {
                working_dir,
                force,
                from_config,
                write_config,
                epoch_duration_ms,
                benchmark_ips,
                with_faucet,
                committee_size,
            } => {
                genesis(
                    from_config,
                    write_config,
                    working_dir,
                    force,
                    epoch_duration_ms,
                    benchmark_ips,
                    with_faucet,
                    committee_size,
                )
                .await
            }
            MySoCommand::GenesisCeremony(cmd) => run(cmd),
            MySoCommand::KeyTool {
                keystore_path: _,
                json,
                cmd,
            } => {
                let config_path = myso_config_dir()?.join(MYSO_CLIENT_CONFIG);
                let mut context = WalletContext::new(&config_path)?;

                cmd.execute(&mut context).await?.print(!json);
                Ok(())
            }
            MySoCommand::ExternalKeys {
                keystore_path: _,
                json,
                cmd,
            } => {
                let client_path = myso_config_dir()?.join(MYSO_CLIENT_CONFIG);
                let mut config = PersistedConfig::<MySoClientConfig>::read(&client_path)?;

                cmd.execute(config.external_keys.as_mut())
                    .await?
                    .print(!json);
                Ok(())
            }
            MySoCommand::Client { config, cmd, json } => {
                if let Some(cmd) = cmd {
                    let mut context = get_wallet_context(&config).await?;
                    cmd.execute(&mut context).await?.print(!json);
                } else {
                    // Print help
                    let mut app: Command = MySoCommand::command();
                    app.build();
                    app.find_subcommand_mut("client").unwrap().print_help()?;
                }
                Ok(())
            }
            MySoCommand::Validator { config, cmd, json } => {
                let mut context = get_wallet_context(&config).await?;
                if let Some(cmd) = cmd {
                    cmd.execute(&mut context).await?.print(!json);
                } else {
                    // Print help
                    let mut app: Command = MySoCommand::command();
                    app.build();
                    app.find_subcommand_mut("validator").unwrap().print_help()?;
                }
                Ok(())
            }
            MySoCommand::Move {
                package_path,
                build_config,
                cmd,
                config: client_config,
            } => {
                let context = get_wallet_context(&client_config).await?;

                match cmd {
                    myso_move::Command::Summary(mut s) if s.package_id.is_some() => {
                        let (_, client) = get_chain_id_and_client(
                            client_config,
                            "myso move summary --package-id <object_id>",
                        )
                        .await?;
                        let Some(mut client) = client else {
                            bail!(
                                "`myso move summary --package-id <object_id>` requires a configured network"
                            );
                        };

                        // If they didn't run with `--bytecode` correct this for them but warn them
                        // to let them know that we are changing it.
                        if !s.summary.bytecode {
                            eprintln!("{}",
                            "[warning] `myso move summary --package-id <object_id>` only supports bytecode summaries. \
                             Falling back to producing a bytecode-based summary. To not get this warning you can run with `--bytecode`".yellow().bold()
                            );
                            s.summary.bytecode = true;
                        }
                        let root_package_id = s
                            .package_id
                            .as_ref()
                            .expect("Safe since we checked in the match statement");

                        // Create a tempdir to download the package bytes to, and then download the
                        // packages bytes there.
                        let package_bytes_location = tempdir()?;
                        let path = package_bytes_location.path();
                        let package_metadata =
                            download_package_and_deps_under(&mut client, path, *root_package_id)
                                .await?;

                        // Now produce the summary, pointing at the tempdir containing the package
                        // bytes.
                        execute_move_command(
                            Some(path),
                            build_config,
                            myso_move::Command::Summary(s),
                            Some(myso_move::CommandMeta::Summary(package_metadata)),
                            &context,
                        )
                        .await?;
                        Ok(())
                    }
                    myso_move::Command::Build(ref build) if build.dump_bytecode_as_base64 => {
                        let rerooted_path = move_cli::base::reroot_path(package_path.as_deref())?;

                        let with_unpublished_deps = build.with_unpublished_dependencies;
                        let environment = find_environment(
                            &rerooted_path,
                            build_config.environment.clone(),
                            &context,
                        )
                        .await?;

                        let mut root_pkg = load_root_pkg_for_publish_upgrade(
                            &context,
                            &build_config,
                            &rerooted_path,
                        )
                        .await?;

                        if !with_unpublished_deps {
                            let _ = check_for_unpublished_deps(&root_pkg, with_unpublished_deps)?;
                        }

                        // explicitly tell the compiler to set unpublished dependencies' addresses
                        // to 0x0
                        let mut config = build_config.clone();
                        config.set_unpublished_deps_to_zero = with_unpublished_deps;

                        let mut pkg = MySoBuildConfig {
                            config,
                            run_bytecode_verifier: true,
                            print_diags_to_stderr: true,
                            environment,
                        }
                        .build_async_from_root_pkg(&mut root_pkg)
                        .await?;

                        if !build.no_tree_shaking {
                            let client = context.grpc_client()?;
                            pkg_tree_shake(client, with_unpublished_deps, &mut pkg).await?;
                        }

                        println!(
                            "{}",
                            json!({
                                "modules": pkg.get_package_base64(with_unpublished_deps),
                                "dependencies": pkg.get_dependency_storage_package_ids(),
                                "digest": pkg.get_package_digest(with_unpublished_deps),
                            })
                        );
                        Ok(())
                    }
                    _ => {
                        execute_move_command(
                            package_path.as_deref(),
                            build_config,
                            cmd,
                            None,
                            &context,
                        )
                        .await
                    }
                }
            }
            MySoCommand::BridgeInitialize {
                network_config,
                client_config,
                bridge_committee_config_path,
            } => {
                // Load the config of the MySo authority.
                let network_config_path = network_config
                    .clone()
                    .unwrap_or(myso_config_dir()?.join(MYSO_NETWORK_CONFIG));
                let network_config: NetworkConfig = PersistedConfig::read(&network_config_path)
                    .map_err(|err| {
                        err.context(format!(
                            "Cannot open MySo network config file at {:?}",
                            network_config_path
                        ))
                    })?;
                let bridge_committee_config: BridgeCommitteeConfig =
                    PersistedConfig::read(&bridge_committee_config_path).map_err(|err| {
                        err.context(format!(
                            "Cannot open Bridge Committee config file at {:?}",
                            bridge_committee_config_path
                        ))
                    })?;

                let config_path =
                    client_config.unwrap_or(myso_config_dir()?.join(MYSO_CLIENT_CONFIG));
                let mut context = WalletContext::new(&config_path)?;
                let rgp = context.get_reference_gas_price().await?;
                let rpc_url = &context.get_active_env()?.rpc;
                let bridge_metrics = Arc::new(BridgeMetrics::new_for_testing());
                let myso_bridge_client = MySoBridgeClient::new(rpc_url, bridge_metrics).await?;
                let bridge_arg = myso_bridge_client
                    .get_mutable_bridge_object_arg_must_succeed()
                    .await;
                assert_eq!(
                    network_config.validator_configs().len(),
                    bridge_committee_config
                        .bridge_authority_port_and_key_path
                        .len()
                );
                for node_config in network_config.validator_configs() {
                    let account_kp = node_config.account_key_pair.keypair();
                    context.add_account(None, account_kp.copy()).await;
                }

                let context = context;
                let mut tasks = vec![];
                for (node_config, (port, key_path)) in network_config
                    .validator_configs()
                    .iter()
                    .zip(bridge_committee_config.bridge_authority_port_and_key_path)
                {
                    let account_kp = node_config.account_key_pair.keypair();
                    let myso_address = MySoAddress::from(&account_kp.public());
                    let gas_obj_ref = context
                        .get_one_gas_object_owned_by_address(myso_address)
                        .await?
                        .expect("Validator does not own any gas objects");
                    let kp = match read_key(&key_path, true)? {
                        MySoKeyPair::Secp256k1(key) => key,
                        _ => unreachable!("we required secp256k1 key in `read_key`"),
                    };

                    // build registration tx
                    let tx = build_committee_register_transaction(
                        myso_address,
                        &gas_obj_ref,
                        bridge_arg,
                        kp.public().as_bytes().to_vec(),
                        &format!("http://127.0.0.1:{port}"),
                        rgp,
                        1000000000,
                    )
                    .unwrap();
                    let signed_tx = context.sign_transaction(&tx).await;
                    tasks.push(context.execute_transaction_must_succeed(signed_tx));
                }
                future::join_all(tasks).await;
                Ok(())
            }
            MySoCommand::FireDrill { fire_drill } => run_fire_drill(fire_drill).await,
            MySoCommand::Analyzer => {
                analyzer::run::<MySoFlavor>(Some(Flavor::MySo));
                Ok(())
            }
            MySoCommand::AnalyzeTrace {
                path,
                output_dir,
                command,
            } => command.execute(path, output_dir).await,
            MySoCommand::ReplayTransaction {
                config,
                replay_config,
            } => {
                let mut context = get_wallet_context(&config).await?;
                if let Some(env_override) = config.env {
                    context = context.with_env_override(env_override);
                }

                let node = get_replay_node(&context).await?;
                let file_config = SR2::load_config_file()?;
                let stable_config = SR2::merge_configs(replay_config, file_config);
                let experimental_config = SR2::ReplayConfigExperimental {
                    node,
                    ..Default::default()
                };

                let artifact_path =
                    SR2::handle_replay_config(&stable_config, &experimental_config, USER_AGENT)
                        .await?;

                if let Some(digest) = &stable_config.digest {
                    SR2::print_effects_or_fork(
                        digest,
                        &artifact_path,
                        stable_config.show_effects,
                        &mut std::io::stdout(),
                    )?;
                }

                Ok(())
            }
            MySoCommand::Completion { generator } => {
                let mut app: Command = MySoCommand::command();
                let name = app.get_name().to_string();
                clap_complete::generate(generator, &mut app, name, &mut std::io::stdout());
                Ok(())
            }
        }
    }
}

/// Starts a local network with the given configuration.
async fn start(
    config: Option<PathBuf>,
    with_faucet: Option<String>,
    with_mydata: Option<String>,
    mydata_repo: Option<PathBuf>,
    with_spot: Option<String>,
    with_poc: Option<String>,
    poc_repo: Option<PathBuf>,
    with_messaging: Option<String>,
    messaging_repo: Option<PathBuf>,
    rpc_args: RpcArgs,
    force_regenesis: bool,
    epoch_duration_ms: Option<u64>,
    fullnode_rpc_port: u16,
    mut data_ingestion_dir: Option<PathBuf>,
    no_full_node: bool,
    committee_size: Option<usize>,
) -> Result<(), anyhow::Error> {
    if force_regenesis {
        ensure!(
            config.is_none(),
            "Cannot pass `--force-regenesis` and `--network.config` at the same time."
        );
    }

    let RpcArgs {
        with_indexer,
        mut with_consistent_store,
        with_graphql,
        with_social_indexer,
        with_social_server,
        with_orderbook,
        with_orderbook_api,
    } = rpc_args;

    // Automatically enable consistent store if GraphQL is enabled
    if with_graphql.is_some() && with_consistent_store.is_none() {
        with_consistent_store = Some("0.0.0.0:9124".to_string());
    }

    // Automatically enable indexer if GraphQL is enabled
    // If with_indexer is None but with_graphql is Some, default to temporary database (Some(None))
    let with_indexer = match (with_indexer, with_graphql.is_some()) {
        (Some(db_url), _) => Some(db_url),
        (None, true) => Some(None),
        (None, false) => None,
    };

    if with_indexer.is_some() {
        ensure!(
            !no_full_node,
            "Cannot start the indexer without a fullnode."
        );
    }

    if with_social_indexer.is_some() {
        ensure!(
            with_indexer.is_some(),
            "Cannot start the social indexer without --with-indexer."
        );
    }

    if with_orderbook.is_some() {
        ensure!(
            with_indexer.is_some(),
            "Cannot start the orderbook indexer without --with-indexer."
        );
    }

    if with_spot.is_some() {
        ensure!(
            with_social_indexer.is_some(),
            "Cannot start `--with-spot` without `--with-social-indexer` (needs social-server for pending-posts)."
        );
    }

    if epoch_duration_ms.is_some() && genesis_blob_exists(config.clone()) && !force_regenesis {
        bail!(
            "Epoch duration can only be set when passing the `--force-regenesis` flag, or when \
            there is no genesis configuration in the default MySo configuration folder or the given \
            network.config argument.",
        );
    }

    let mut swarm_builder = Swarm::builder();

    // If this is set, then no data will be persisted between runs, and a new genesis will be
    // generated each run.
    let config_dir = if force_regenesis {
        let committee_size = match committee_size {
            Some(x) => NonZeroUsize::new(x),
            None => NonZeroUsize::new(1),
        }
        .ok_or_else(|| anyhow!("Committee size must be at least 1."))?;
        swarm_builder = swarm_builder.committee_size(committee_size);
        let genesis_config = GenesisConfig::custom_genesis(1, 100);
        swarm_builder = swarm_builder
            .with_genesis_config(genesis_config)
            .with_objects(
                myso_framework::BuiltInFramework::iter_system_packages()
                    .map(|p| p.genesis_object()),
            );
        let epoch_duration_ms = epoch_duration_ms.unwrap_or(DEFAULT_EPOCH_DURATION_MS);
        swarm_builder = swarm_builder
            .with_epoch_duration_ms(epoch_duration_ms)
            .with_reference_gas_price(LOCAL_REFERENCE_GAS_PRICE);
        mysten_common::tempdir()?.keep()
    } else {
        // If the config path looks like a YAML file, it is treated as if it is the network.yaml
        // overriding the network.yaml found in the myso config directry. Otherwise it is treated as
        // the myso config directory for backwards compatibility with `myso-test-validator`.
        let (network_config_path, myso_config_path) = match config {
            Some(config)
                if config.is_file()
                    && config
                        .extension()
                        .is_some_and(|e| e == "yml" || e == "yaml") =>
            {
                if committee_size.is_some() {
                    eprintln!(
                        "{}",
                        "[warning] The committee-size arg wil be ignored as a network \
                            configuration already exists. To change the committee-size, you'll \
                            have to adjust the network configuration file or regenerate a genesis \
                            with the desired committee size. See `myso genesis --help` for more \
                            information."
                            .yellow()
                            .bold()
                    );
                }
                (config, myso_config_dir()?)
            }

            Some(config) => {
                if committee_size.is_some() {
                    eprintln!(
                        "{}",
                        "[warning] The committee-size arg wil be ignored as a network \
                            configuration already exists. To change the committee-size, you'll \
                            have to adjust the network configuration file or regenerate a genesis \
                            with the desired committee size. See `myso genesis --help` for more \
                            information."
                            .yellow()
                            .bold()
                    );
                }
                (config.join(MYSO_NETWORK_CONFIG), config)
            }

            None => {
                let myso_config = myso_config_dir()?;
                let network_config = myso_config.join(MYSO_NETWORK_CONFIG);

                if !network_config.exists() {
                    genesis(
                        None,
                        None,
                        None,
                        false,
                        epoch_duration_ms,
                        None,
                        false,
                        committee_size,
                    )
                    .await
                    .map_err(|_| {
                        anyhow!(
                            "Cannot run genesis with non-empty MySo config directory: {}.\n\n\
                                If you are trying to run a local network without persisting the \
                                data (so a new genesis that is randomly generated and will not be \
                                saved once the network is shut down), use --force-regenesis flag.\n\
                                If you are trying to persist the network data and start from a new \
                                genesis, use myso genesis --help to see how to generate a new \
                                genesis.",
                            myso_config.display(),
                        )
                    })?;
                } else if committee_size.is_some() {
                    eprintln!(
                        "{}",
                        "[warning] The committee-size arg wil be ignored as a network \
                            configuration already exists. To change the committee-size, you'll \
                            have to adjust the network configuration file or regenerate a genesis \
                            with the desired committee size. See `myso genesis --help` for more \
                            information."
                            .yellow()
                            .bold()
                    );
                }

                (network_config, myso_config)
            }
        };

        // Load the config of the MySo authority.
        let network_config: NetworkConfig =
            PersistedConfig::read(&network_config_path).map_err(|err| {
                err.context(format!(
                    "Cannot open MySo network config file at {:?}",
                    network_config_path
                ))
            })?;

        swarm_builder = swarm_builder
            .dir(myso_config_path.clone())
            .with_network_config(network_config);

        myso_config_path
    };

    // The indexer requires checkpoint blobs under `data_ingestion_dir`. Persist them under the
    // network config dir (next to the embedded Postgres data) instead of a fresh temp path each
    // run so watermarks stay aligned with on-disk checkpoints across restarts.
    if with_indexer.is_some() && data_ingestion_dir.is_none() {
        let ingestion = config_dir.join("data_ingestion");
        std::fs::create_dir_all(&ingestion).with_context(|| {
            format!(
                "Failed to create data ingestion directory {} (required for --with-indexer)",
                ingestion.display()
            )
        })?;
        info!(
            "Checkpoint blobs for indexers will be written under {}",
            ingestion.display()
        );
        data_ingestion_dir = Some(ingestion);
    }

    if let Some(ref dir) = data_ingestion_dir {
        swarm_builder = swarm_builder.with_data_ingestion_dir(dir.clone());
    }

    let fullnode_rpc_port = resolve_listening_port(fullnode_rpc_port, "fullnode RPC");
    let mut fullnode_rpc_address = myso_config::node::default_json_rpc_address();
    fullnode_rpc_address.set_port(fullnode_rpc_port);

    if no_full_node {
        swarm_builder = swarm_builder.with_fullnode_count(0);
    } else {
        let rpc_config = myso_config::RpcConfig {
            enable_indexing: Some(true),
            ..Default::default()
        };

        swarm_builder = swarm_builder
            .with_fullnode_count(1)
            .with_fullnode_rpc_addr(fullnode_rpc_address)
            .with_fullnode_rpc_config(rpc_config);
    }

    // Fresh persisted configs and every `--force-regenesis` temp dir lack this marker.
    let run_local_init = !config_dir.join(LOCALNET_INITIALIZED_MARKER).is_file();

    let mut swarm = swarm_builder.build();
    swarm.launch().await?;
    // Let nodes connect to one another
    tokio::time::sleep(tokio::time::Duration::from_secs(2)).await;
    info!("Cluster started");

    let fullnode_rpc_url = socket_addr_to_url(fullnode_rpc_address)?
        .to_string()
        .trim_end_matches("/")
        .to_string();
    info!("Fullnode RPC URL: {fullnode_rpc_url}");

    let prometheus_registry = Registry::new();
    let mut rpc_services = Service::new();

    let debug_heavy_sidecars = cfg!(debug_assertions)
        && (with_messaging.is_some()
            || with_indexer.is_some()
            || with_social_indexer.is_some()
            || with_graphql.is_some()
            || with_mydata.is_some()
            || with_orderbook.is_some()
            || with_poc.is_some()
            || with_spot.is_some());

    // Set-up the database for the indexer, if needed
    let (_database, database_url) = match with_indexer {
        None => (None, None),

        // Temporary (local) database in config directory
        Some(None) => {
            let pg_dir = config_dir.join("indexer");
            let port = get_available_port();

            info!("Starting local PostgreSQL database at {pg_dir:?} on port {port}");

            // Check if PostgreSQL tools are available before attempting to start
            for cmd in ["postgres", "initdb", "pg_isready"] {
                if std::process::Command::new(cmd)
                    .arg("--version")
                    .output()
                    .is_err()
                {
                    bail!(
                        "PostgreSQL command '{}' not found. Please install PostgreSQL.\n\
                        On macOS: brew install postgresql@16\n\
                        On Ubuntu/Debian: sudo apt-get install postgresql-16\n\
                        On Fedora: sudo dnf install postgresql-server",
                        cmd
                    );
                }
            }

            let db = if pg_dir.exists() {
                LocalDatabase::new(pg_dir, port)
                    .context("Failed to start local PostgreSQL database")?
            } else {
                LocalDatabase::new_initdb(pg_dir, port)
                    .context("Failed to initialize and start local PostgreSQL database")?
            };

            let url = db.url().clone();
            info!("Starting indexer with local database");
            (Some(db), Some(url))
        }

        // Use provided database URL
        Some(Some(url)) => {
            info!("Starting indexer with provided database");
            (None, Some(url))
        }
    };

    let pipelines = if let Some(ref db_url) = database_url {
        let client_args = ClientArgs {
            ingestion: IngestionClientArgs {
                local_ingestion_path: data_ingestion_dir.clone(),
                ..Default::default()
            },
            ..Default::default()
        };

        let indexer = setup_indexer(
            db_url.clone(),
            local_myso_start_db_args(),
            IndexerArgs::default(),
            client_args,
            IndexerConfig::for_test(),
            None,
            &prometheus_registry,
        )
        .await
        .context("Failed to setup indexer")?;

        let pipelines = indexer.pipelines().map(|s| s.to_string()).collect();
        rpc_services = rpc_services.merge(indexer.run().await.context("Failed to start indexer")?);

        info!("Indexer started with pipelines: {pipelines:?}");
        pipelines
    } else {
        vec![]
    };

    // Preferred base for embedded indexers' Prometheus listeners (9184 is the default in
    // `MetricsArgs` for standalone binaries). Scan upward if a port is already in use.
    let mut auxiliary_metrics_port: u16 = 9185;

    let mut social_database_url_for_graphql: Option<Url> = None;
    let mut social_server_public_url: Option<String> = None;

    if let (Some(db_url), Some(social_indexer_opt)) =
        (database_url.as_ref(), with_social_indexer.as_ref())
    {
        info!(
            "Starting social indexer (profiles, governance, platforms, posts, etc.) — \
             required for governance tables and social API"
        );

        let social_database_url = match social_indexer_opt.as_ref() {
            Some(url) => url.clone(),
            None => ensure_database(db_url, "social")
                .await
                .context("Failed to create social database")?,
        };

        social_database_url_for_graphql = Some(social_database_url.clone());

        let client_args = ClientArgs {
            ingestion: IngestionClientArgs {
                local_ingestion_path: data_ingestion_dir.clone(),
                ..Default::default()
            },
            ..Default::default()
        };

        let social_indexer_metrics_addr =
            bind_next_auxiliary_metrics_addr(&mut auxiliary_metrics_port);
        let social_server_metrics_addr =
            bind_next_auxiliary_metrics_addr(&mut auxiliary_metrics_port);

        let social_indexer_service = social_indexer::setup_social_indexer(
            social_database_url.clone(),
            local_myso_start_db_args(),
            IndexerArgs::default(),
            client_args,
            myso_indexer_alt_metrics::MetricsArgs {
                metrics_address: social_indexer_metrics_addr,
            },
            &prometheus_registry,
        )
        .await
        .context("Failed to setup social indexer")?;

        rpc_services = rpc_services.merge(social_indexer_service);

        let social_server_addr = ensure_bindable_socket_addr(
            match with_social_server.as_ref() {
                Some(input) => parse_host_port(input.clone(), DEFAULT_SOCIAL_SERVER_PORT)
                    .context("Invalid social server host and port")?,
                None => SocketAddr::from(([0, 0, 0, 0], DEFAULT_SOCIAL_SERVER_PORT)),
            },
            "social server",
        );

        let social_server_service = myso_social_server::server::start_server(
            social_server_addr.port(),
            social_database_url,
            None,
            local_myso_start_db_args(),
            social_server_metrics_addr,
            &prometheus_registry,
        )
        .await
        .context("Failed to start social server")?;

        rpc_services = rpc_services.merge(social_server_service);

        social_server_public_url = Some(format!("http://127.0.0.1:{}", social_server_addr.port()));

        info!(
            "Social indexer and server started — API on port {}, metrics on {} and {}",
            social_server_addr.port(),
            social_indexer_metrics_addr,
            social_server_metrics_addr
        );
    }

    if let (Some(db_url), Some(orderbook_opt)) = (database_url.as_ref(), with_orderbook.as_ref()) {
        info!("Starting orderbook indexer and REST API");

        let orderbook_database_url = match orderbook_opt.as_ref() {
            Some(url) => url.clone(),
            None => ensure_database(db_url, "orderbook")
                .await
                .context("Failed to create orderbook database")?,
        };

        let client_args = ClientArgs {
            ingestion: IngestionClientArgs {
                local_ingestion_path: data_ingestion_dir.clone(),
                ..Default::default()
            },
            ..Default::default()
        };

        let orderbook_indexer_metrics_addr =
            bind_next_auxiliary_metrics_addr(&mut auxiliary_metrics_port);
        let orderbook_api_metrics_addr =
            bind_next_auxiliary_metrics_addr(&mut auxiliary_metrics_port);

        let orderbook_packages = [Package::Orderbook, Package::OrderbookMargin];

        let orderbook_indexer_service = build_orderbook_indexer(
            orderbook_database_url.clone(),
            local_myso_start_db_args(),
            IndexerArgs::default(),
            client_args,
            myso_indexer_alt_metrics::MetricsArgs {
                metrics_address: orderbook_indexer_metrics_addr,
            },
            &prometheus_registry,
            OrderbookEnv::Local,
            &orderbook_packages,
        )
        .await
        .context("Failed to setup orderbook indexer")?;

        rpc_services = rpc_services.merge(orderbook_indexer_service);

        let orderbook_api_addr = ensure_bindable_socket_addr(
            match with_orderbook_api.as_ref() {
                Some(input) => parse_host_port(input.clone(), DEFAULT_ORDERBOOK_API_PORT)
                    .context("Invalid orderbook API host and port")?,
                None => SocketAddr::from(([0, 0, 0, 0], DEFAULT_ORDERBOOK_API_PORT)),
            },
            "orderbook API",
        );

        let orderbook_rpc_url = Url::parse(&fullnode_rpc_url)
            .with_context(|| format!("Invalid fullnode RPC URL: {fullnode_rpc_url}"))?;

        let (orderbook_pkg, token_pkg, treasury_id) = orderbook_api_config_for_local_myso_start();

        let orderbook_api_service = myso_orderbook_server::server::start_server(
            orderbook_api_addr.port(),
            orderbook_database_url,
            local_myso_start_db_args(),
            orderbook_rpc_url,
            orderbook_api_metrics_addr,
            orderbook_pkg,
            token_pkg,
            treasury_id,
            30,
            None,
            Some(LOCAL_MYSO_START_ORDERBOOK_ADMIN_TOKEN.to_string()),
            &prometheus_registry,
        )
        .await
        .context("Failed to start orderbook API server")?;

        rpc_services = rpc_services.merge(orderbook_api_service);

        info!(
            "Orderbook indexer and API started — API on port {} (admin Bearer: {}), metrics on {} and {}",
            orderbook_api_addr.port(),
            LOCAL_MYSO_START_ORDERBOOK_ADMIN_TOKEN,
            orderbook_indexer_metrics_addr,
            orderbook_api_metrics_addr
        );
    }

    let consistent_store_url = if let Some(input) = with_consistent_store {
        let address = ensure_bindable_socket_addr(
            parse_host_port(input, DEFAULT_CONSISTENT_STORE_PORT)
                .context("Invalid consistent store host and port")?,
            "consistent store",
        );

        let client_args = ClientArgs {
            ingestion: IngestionClientArgs {
                local_ingestion_path: data_ingestion_dir.clone(),
                ..Default::default()
            },
            ..Default::default()
        };

        let consistent_args = ConsistentArgs {
            rpc_listen_address: address,
            ..Default::default()
        };

        rpc_services = rpc_services.merge(
            start_consistent_store(
                config_dir.join("consistent_store"),
                IndexerArgs::default(),
                client_args,
                consistent_args,
                "0.0.0",
                ConsistentConfig::for_test(),
                &prometheus_registry,
            )
            .await
            .context("Failed to start Consistent Store")?,
        );

        info!("Consistent Store started at {address}");
        Some(address)
    } else {
        None
    };

    if let Some(input) = with_graphql {
        let address = ensure_bindable_socket_addr(
            parse_host_port(input, DEFAULT_GRAPHQL_PORT)
                .context("Invalid graphql host and port")?,
            "GraphQL",
        );

        info!("Starting the GraphQL service at {address}");

        let graphql_args = GraphQlArgs {
            rpc_listen_address: address,
            no_ide: false,
        };

        let consistent_store_url = consistent_store_url.map(socket_addr_to_url).transpose()?;
        let consistent_reader_args = ConsistentReaderArgs {
            consistent_store_url,
            ..Default::default()
        };

        let fullnode_args = FullnodeArgs {
            fullnode_rpc_url: Some(fullnode_rpc_url.clone()),
        };

        let mut graphql_config = GraphQlConfig::default();
        graphql_config.zklogin.env = myso_indexer_alt_graphql::config::ZkLoginEnv::Test;

        rpc_services = rpc_services.merge(
            start_graphql(
                database_url.clone(),
                social_database_url_for_graphql.clone(),
                fullnode_args,
                local_myso_start_db_args(),
                GraphQlKvArgs::default(),
                consistent_reader_args,
                graphql_args,
                SystemPackageTaskArgs::default(),
                "0.0.0",
                graphql_config,
                pipelines,
                &prometheus_registry,
            )
            .await
            .context("Failed to start GraphQL server")?,
        );

        info!("GraphQL started at {address}");
    }

    // Update the wallet_context with the configured fullnode rpc url so client operations will
    // succeed if a non-default port was provided.

    if config_dir.join(MYSO_CLIENT_CONFIG).exists() {
        let _ = update_wallet_config_rpc(config_dir.clone(), fullnode_rpc_url.clone()).await?;
    }

    if with_mydata.is_some() && !config_dir.join(MYSO_CLIENT_CONFIG).is_file() && !run_local_init {
        bail!(
            "`--with-mydata` requires a client configuration at {:?}. \
             Run `myso genesis` (or use `--force-regenesis`, which creates one for the ephemeral network).",
            config_dir.join(MYSO_CLIENT_CONFIG)
        );
    }

    if run_local_init {
        prepare_localnet_client(
            &mut swarm,
            &config_dir,
            &fullnode_rpc_url,
            force_regenesis,
            with_mydata.is_some(),
            with_faucet.is_some(),
        )
        .await?;
        let marker = config_dir.join(LOCALNET_INITIALIZED_MARKER);
        fs::write(&marker, b"").with_context(|| {
            format!("Failed to write localnet init marker {}", marker.display())
        })?;
    }

    let mut mydata_child: Option<tokio::process::Child> = None;
    if let Some(input) = with_mydata {
        let listen = ensure_bindable_socket_addr(
            parse_host_port(input, DEFAULT_MYDATA_KEY_SERVER_PORT)
                .map_err(|_| anyhow!("Invalid MyData key server host and port"))?,
            "MyData key server",
        );
        let repo = crate::local_mydata::resolve_mydata_repo(mydata_repo);
        let metrics_port = get_available_port();
        let (secrets, child) = crate::local_mydata::bootstrap_and_spawn_key_server(
            repo,
            &config_dir,
            &fullnode_rpc_url,
            listen,
            metrics_port,
        )
        .await?;
        crate::local_mydata::log_mydata_secrets_once(&secrets);
        mydata_child = Some(child);
    }

    // --- External sidecars: spot / poc / messaging ---
    let mut sidecars = crate::local_sidecars::LocalSidecars::empty();
    sidecars.mydata = mydata_child;

    let need_poc = with_poc.is_some();
    let poc_api_port = if let Some(ref input) = with_poc {
        let addr = ensure_bindable_socket_addr(
            parse_host_port(input.clone(), DEFAULT_POC_API_PORT)
                .map_err(|_| anyhow!("Invalid PoC API host and port"))?,
            "PoC API",
        );
        addr.port()
    } else {
        DEFAULT_POC_API_PORT
    };

    if need_poc {
        info!(
            "Starting Proof of Creativity docker stack (--profile app, includes discovery-worker)"
        );
        let info = crate::local_poc::spawn_poc_stack(poc_repo, poc_api_port)
            .await
            .context("Failed to start PoC docker stack")?;
        crate::local_poc::log_poc_once(&info);
        sidecars.poc = Some(info);
    }

    if let Some(input) = with_spot {
        let social_url = social_server_public_url.clone().ok_or_else(|| {
            anyhow!("`--with-spot` requires social server (enable `--with-social-indexer`)")
        })?;
        let listen = ensure_bindable_socket_addr(
            parse_host_port(input, DEFAULT_SPOT_ORACLE_PORT)
                .map_err(|_| anyhow!("Invalid spot-oracle host and port"))?,
            "spot-oracle",
        );
        info!("Starting SPoT oracle at {listen}");
        let (info, child) =
            crate::local_spot_oracle::spawn_spot_oracle(listen, &fullnode_rpc_url, &social_url)
                .await
                .context("Failed to start spot-oracle")?;
        crate::local_spot_oracle::log_spot_once(&info);
        sidecars.spot = Some(child);
    }

    if let Some(input) = with_messaging {
        let listen = ensure_bindable_socket_addr(
            parse_host_port(input, DEFAULT_MESSAGING_RELAYER_PORT)
                .map_err(|_| anyhow!("Invalid messaging relayer host and port"))?,
            "messaging relayer",
        );
        info!("Starting messaging relayer at {listen}");
        let (info, child) = crate::local_messaging::spawn_messaging_relayer(
            listen,
            messaging_repo,
            &fullnode_rpc_url,
            social_server_public_url.as_deref(),
        )
        .await
        .context("Failed to start messaging relayer")?;
        crate::local_messaging::log_messaging_once(&info);
        sidecars.messaging = Some(child);
    }

    if debug_heavy_sidecars {
        info!(
            "Debug build with sidecars: checkpoint settlement waits retry under load. \
             For long local sessions prefer `cargo run --release -p myso`, or set \
             MYSO_SETTLEMENT_EFFECTS_TIMEOUT_SECS=30."
        );
    }

    if let Some(input) = with_faucet {
        let faucet_address = ensure_bindable_socket_addr(
            parse_host_port(input, DEFAULT_FAUCET_PORT)
                .map_err(|_| anyhow!("Invalid faucet host and port"))?,
            "faucet",
        );

        info!("Starting the faucet service at {faucet_address}");

        let host_ip = match faucet_address {
            SocketAddr::V4(addr) => *addr.ip(),
            _ => bail!("Faucet configuration requires an IPv4 address"),
        };

        let mut config = FaucetConfig {
            host_ip,
            port: faucet_address.port(),
            amount: DEFAULT_FAUCET_MIST_AMOUNT,
            ..Default::default()
        };
        config.write_ahead_log = config_dir.join("faucet.wal");

        const FAUCET_CONCURRENCY_LIMIT: usize = 30;

        let local_faucet = SimpleFaucet::new(
            create_wallet_context(config.wallet_client_timeout_secs, config_dir.clone()).await?,
            &prometheus_registry,
            &config.write_ahead_log,
            config.clone(),
        )
        .await?;

        let app_state = Arc::new(AppState {
            faucet: local_faucet,
            config,
        });

        start_faucet(app_state, FAUCET_CONCURRENCY_LIMIT, &prometheus_registry).await?;
    }

    // Run health check loop until Ctrl+C or failure
    let mut interval = interval(Duration::from_secs(3));
    let mut unhealthy = 0;

    loop {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {
                info!("Received Ctrl+C, shutting down...");
                break;
            }
            _ = interval.tick() => {}
        }

        for node in swarm.validator_nodes() {
            let Err(e) = node.health_check(true).await else {
                unhealthy = 0;
                break;
            };

            unhealthy += 1;
            if unhealthy > 3 {
                sidecars.shutdown().await;
                return Err(e.into());
            }
        }
    }

    sidecars.shutdown().await;

    info!("Shutting down RPC services...");
    rpc_services.shutdown().await?;
    Ok(())
}

async fn genesis(
    from_config: Option<PathBuf>,
    write_config: Option<PathBuf>,
    working_dir: Option<PathBuf>,
    force: bool,
    epoch_duration_ms: Option<u64>,
    benchmark_ips: Option<Vec<String>>,
    with_faucet: bool,
    committee_size: Option<usize>,
) -> Result<(), anyhow::Error> {
    let myso_config_dir = &match working_dir {
        // if a directory is specified, it must exist (it
        // will not be created)
        Some(v) => v,
        // create default MySo config dir if not specified
        // on the command line and if it does not exist
        // yet
        None => {
            let config_path = myso_config_dir()?;
            fs::create_dir_all(&config_path)?;
            config_path
        }
    };

    // if MySo config dir is not empty then either clean it
    // up (if --force/-f option was specified or report an
    // error
    let dir = myso_config_dir.read_dir().map_err(|err| {
        anyhow!(err).context(format!("Cannot open MySo config dir {:?}", myso_config_dir))
    })?;
    let files = dir.collect::<Result<Vec<_>, _>>()?;

    let client_path = myso_config_dir.join(MYSO_CLIENT_CONFIG);
    let keystore_path = myso_config_dir.join(MYSO_KEYSTORE_FILENAME);

    if write_config.is_none() && !files.is_empty() {
        if force {
            // check old keystore and client.yaml is compatible
            let is_compatible = FileBasedKeystore::load_or_create(&keystore_path).is_ok()
                && PersistedConfig::<MySoClientConfig>::read(&client_path).is_ok();
            // Keep keystore and client.yaml if they are compatible
            if is_compatible {
                for file in files {
                    let path = file.path();
                    if path != client_path && path != keystore_path {
                        if path.is_file() {
                            fs::remove_file(path)
                        } else {
                            fs::remove_dir_all(path)
                        }
                        .map_err(|err| {
                            anyhow!(err).context(format!("Cannot remove file {:?}", file.path()))
                        })?;
                    }
                }
            } else {
                fs::remove_dir_all(myso_config_dir).map_err(|err| {
                    anyhow!(err).context(format!(
                        "Cannot remove MySo config dir {:?}",
                        myso_config_dir
                    ))
                })?;
                fs::create_dir(myso_config_dir).map_err(|err| {
                    anyhow!(err).context(format!(
                        "Cannot create MySo config dir {:?}",
                        myso_config_dir
                    ))
                })?;
            }
        } else if files.len() != 2 || !client_path.exists() || !keystore_path.exists() {
            bail!(
                "Cannot run genesis with non-empty MySo config directory {}, please use the --force/-f option to remove the existing configuration",
                myso_config_dir.to_str().unwrap()
            );
        }
    }

    let network_path = myso_config_dir.join(MYSO_NETWORK_CONFIG);
    let genesis_path = myso_config_dir.join(MYSO_GENESIS_FILENAME);

    let mut genesis_conf = match from_config {
        Some(path) => PersistedConfig::read(&path)?,
        None => {
            if let Some(ips) = benchmark_ips {
                // Make a keystore containing the key for the genesis gas object.
                let path = myso_config_dir.join(MYSO_BENCHMARK_GENESIS_GAS_KEYSTORE_FILENAME);
                let mut keystore = FileBasedKeystore::load_or_create(&path)?;
                for gas_key in GenesisConfig::benchmark_gas_keys(ips.len()) {
                    keystore.import(None, gas_key).await?;
                }
                keystore.save().await?;

                // Make a new genesis config from the provided ip addresses.
                GenesisConfig::new_for_benchmarks(&ips)
            } else if keystore_path.exists() {
                let existing_keys = FileBasedKeystore::load_or_create(&keystore_path)?.addresses();
                GenesisConfig::for_local_testing_with_addresses(existing_keys)
            } else {
                GenesisConfig::for_local_testing()
            }
        }
    };

    // Adds an extra faucet account to the genesis
    if with_faucet {
        info!("Adding faucet account in genesis config...");
        genesis_conf = genesis_conf.add_faucet_account();
    }

    if let Some(path) = write_config {
        let persisted = genesis_conf.persisted(&path);
        persisted.save()?;
        return Ok(());
    }

    let validator_info = genesis_conf.validator_config_info.take();
    let ssfn_info = genesis_conf.ssfn_config_info.take();

    let builder = ConfigBuilder::new(myso_config_dir).with_objects(
        myso_framework::BuiltInFramework::iter_system_packages().map(|p| p.genesis_object()),
    );
    if let Some(epoch_duration_ms) = epoch_duration_ms {
        genesis_conf.parameters.epoch_duration_ms = epoch_duration_ms;
    }
    let committee_size = match committee_size {
        Some(x) => NonZeroUsize::new(x),
        None => NonZeroUsize::new(1),
    }
    .ok_or_else(|| anyhow!("Committee size must be at least 1."))?;

    let mut network_config = if let Some(validators) = validator_info {
        builder
            .with_reference_gas_price(LOCAL_REFERENCE_GAS_PRICE)
            .with_genesis_config(genesis_conf)
            .with_validators(validators)
            .build()
    } else {
        builder
            .with_reference_gas_price(LOCAL_REFERENCE_GAS_PRICE)
            .committee_size(committee_size)
            .with_genesis_config(genesis_conf)
            .build()
    };

    let mut keystore = FileBasedKeystore::load_or_create(&keystore_path)?;
    for key in &network_config.account_keys {
        keystore
            .import(None, MySoKeyPair::Ed25519(key.copy()))
            .await?;
    }
    let active_address = keystore.addresses().pop();

    network_config.genesis.save(&genesis_path)?;
    for validator in &mut network_config.validator_configs {
        validator.genesis = myso_config::node::Genesis::new_from_file(&genesis_path);
    }

    info!("Network genesis completed.");
    network_config.save(&network_path)?;
    info!("Network config file is stored in {:?}.", network_path);

    info!("Client keystore is stored in {:?}.", keystore_path);

    let fullnode_config = FullnodeConfigBuilder::new()
        .with_config_directory(FULL_NODE_DB_PATH.into())
        .with_rpc_addr(myso_config::node::default_json_rpc_address())
        .build(&mut OsRng, &network_config);

    fullnode_config.save(myso_config_dir.join(MYSO_FULLNODE_CONFIG))?;
    let mut ssfn_nodes = vec![];
    if let Some(ssfn_info) = ssfn_info {
        for (i, ssfn) in ssfn_info.into_iter().enumerate() {
            let path =
                myso_config_dir.join(myso_config::ssfn_config_file(ssfn.p2p_address.clone(), i));
            // join base fullnode config with each SsfnGenesisConfig entry
            let ssfn_config = FullnodeConfigBuilder::new()
                .with_config_directory(FULL_NODE_DB_PATH.into())
                .with_p2p_external_address(ssfn.p2p_address)
                .with_network_key_pair(ssfn.network_key_pair)
                .with_p2p_listen_address("0.0.0.0:8084".parse().unwrap())
                .with_db_path(PathBuf::from("/opt/myso/db/authorities_db/full_node_db"))
                .with_network_address("/ip4/0.0.0.0/tcp/8080/http".parse().unwrap())
                .with_metrics_address("0.0.0.0:9184".parse().unwrap())
                .with_admin_interface_port(1337)
                .with_json_rpc_address("0.0.0.0:9000".parse().unwrap())
                .with_genesis(Genesis::new_from_file("/opt/myso/config/genesis.blob"))
                .build(&mut OsRng, &network_config);
            ssfn_nodes.push(ssfn_config.clone());
            ssfn_config.save(path)?;
        }

        let ssfn_seed_peers: Vec<SeedPeer> = ssfn_nodes
            .iter()
            .map(|config| SeedPeer {
                peer_id: Some(anemo::PeerId(
                    config.network_key_pair().public().0.to_bytes(),
                )),
                address: config.p2p_config.external_address.clone().unwrap(),
            })
            .collect();

        for (i, mut validator) in network_config
            .into_validator_configs()
            .into_iter()
            .enumerate()
        {
            let path = myso_config_dir.join(myso_config::validator_config_file(
                validator.network_address.clone(),
                i,
            ));
            let mut val_p2p = validator.p2p_config.clone();
            val_p2p.seed_peers = ssfn_seed_peers.clone();
            validator.p2p_config = val_p2p;
            validator.save(path)?;
        }
    } else {
        for (i, validator) in network_config
            .into_validator_configs()
            .into_iter()
            .enumerate()
        {
            let path = myso_config_dir.join(myso_config::validator_config_file(
                validator.network_address.clone(),
                i,
            ));
            validator.save(path)?;
        }
    }

    let mut client_config = if client_path.exists() {
        PersistedConfig::read(&client_path)?
    } else {
        MySoClientConfig::new(keystore.into())
    };

    if client_config.active_address.is_none() {
        client_config.active_address = active_address;
    }

    let rpc = socket_addr_to_url(fullnode_config.json_rpc_address)?
        .to_string()
        .trim_end_matches("/")
        .to_string();
    client_config.add_env(MySoEnv {
        alias: "localnet".to_string(),
        rpc,
        ws: None,
        basic_auth: None,
        chain_id: None,
    });
    client_config.add_env(MySoEnv::devnet());

    if client_config.active_env.is_none() {
        client_config.active_env = client_config.envs.first().map(|env| env.alias.clone());
    }

    client_config.save(&client_path)?;
    info!("Client config file is stored in {:?}.", client_path);

    Ok(())
}

/// If `wallet_conf_file` (or the default config file if None) doesn't exist, prompt the user and
/// then create it (along with a new keystore file in the same directory). The prompt is skipped if
/// `accept_defaults` is true.
async fn prompt_if_no_config(
    wallet_conf_file: &Path,
    accept_defaults: bool,
) -> Result<(), anyhow::Error> {
    if wallet_conf_file.exists() {
        return Ok(());
    }

    // prompt user
    if !accept_defaults {
        println!(
            "No myso config found in `{}`, create one [Y/n]?",
            wallet_conf_file.to_string_lossy()
        );
        let response = read_line()?.trim().to_lowercase();
        if !response.is_empty() && response != "y" {
            bail!("No config found, aborting");
        }
    }

    // make keystore
    let config_dir = wallet_conf_file
        .parent()
        .ok_or_else(|| anyhow!("Error: {wallet_conf_file:?} is an invalid file path"))?;

    let (keystore, address) =
        create_default_keystore(&config_dir.join(MYSO_KEYSTORE_FILENAME)).await?;

    // make config file
    let default_env = MySoEnv::testnet();
    let default_env_name = default_env.alias.clone();
    MySoClientConfig {
        keystore,
        envs: vec![
            default_env,
            MySoEnv::mainnet(),
            MySoEnv::devnet(),
            MySoEnv::localnet(),
        ],
        external_keys: None,
        active_address: Some(address),
        active_env: Some(default_env_name.clone()),
    }
    .persisted(wallet_conf_file)
    .save()?;
    println!("Created {wallet_conf_file:?}");
    println!("Set active environment to {default_env_name}");

    Ok(())
}

/// Create a keystore with a single key at `keystore_file`; returns the created keystore and
/// address
async fn create_default_keystore(keystore_file: &Path) -> anyhow::Result<(Keystore, MySoAddress)> {
    let mut keystore = Keystore::from(FileBasedKeystore::load_or_create(
        &keystore_file.to_path_buf(),
    )?);
    let key_scheme = myso_keys::key_derive::DEFAULT_ACCOUNT_KEY_SCHEME;
    let (new_address, key_pair, scheme, phrase) = generate_new_key(key_scheme, None, None)?;
    keystore.import(None, key_pair).await?;
    let alias = keystore.get_alias(&new_address)?;

    println!(
        "Generated new keypair and alias for address with scheme {:?} [{alias}: {new_address}]",
        scheme.to_string()
    );
    println!("  secret recovery phrase : [{phrase}]");

    Ok((keystore, new_address))
}

/// Read a single line from stdin and return it
fn read_line() -> Result<String, anyhow::Error> {
    let mut s = String::new();
    let _ = stdout().flush();
    io::stdin().read_line(&mut s)?;
    Ok(s.trim_end().to_string())
}

/// Get the currently configured wallet context, creating one if it doesn't exist
async fn get_wallet_context(client_config: &MySoEnvConfig) -> Result<WalletContext, anyhow::Error> {
    let wallet_conf_file = client_config
        .config
        .clone()
        .unwrap_or(myso_config_dir()?.join(MYSO_CLIENT_CONFIG));

    prompt_if_no_config(&wallet_conf_file, client_config.accept_defaults).await?;
    let mut context = WalletContext::new(&wallet_conf_file)?;

    if let Some(env_override) = &client_config.env {
        context = context.with_env_override(env_override.clone());
    }

    Ok(context)
}

/// Get the currently configured client.
async fn get_client(
    client_config: MySoEnvConfig,
    command_err_string: &str,
) -> Result<Client, anyhow::Error> {
    let context = get_wallet_context(&client_config).await?;
    let mut client = context.grpc_client()?;
    if client.get_latest_checkpoint().await.is_err() {
        bail!(
            "`{command_err_string}` requires a connection to the network. \
             Current active network is {} but failed to connect to it.",
            context.config.active_env.as_ref().unwrap()
        );
    };

    Ok(client)
}

/// Get the currently configured client, and the chain ID for that client.
async fn get_chain_id_and_client(
    client_config: MySoEnvConfig,
    command_err_string: &str,
) -> anyhow::Result<(Option<String>, Option<Client>)> {
    let client = get_client(client_config, command_err_string).await?;

    Ok((
        client
            .get_chain_identifier()
            .await
            .ok()
            .map(|chain| chain.to_string()),
        Some(client),
    ))
}

/// Try to resolve an ObjectID to a MovePackage
async fn resolve_package(client: &mut Client, package_id: ObjectID) -> anyhow::Result<MovePackage> {
    let object = client.get_object(package_id).await?;

    let Some(package) = object.data.try_as_package() else {
        bail!("Object {} is not a package.", package_id);
    };

    Ok(package.to_owned())
}

/// Download the package's modules and its dependencies to the specified path.
async fn download_package_and_deps_under(
    client: &mut Client,
    path: &Path,
    package_id: ObjectID,
) -> anyhow::Result<PackageSummaryMetadata> {
    let mut dependencies = BTreeMap::new();
    let mut linkage = BTreeMap::new();
    let mut type_origins = BTreeMap::new();

    let root_package = resolve_package(client, package_id).await?;
    for (original_id, pkg_info) in root_package.linkage_table().iter() {
        let package = resolve_package(client, pkg_info.upgraded_id).await?;
        let relative_package_path = package
            .id()
            .deref()
            .to_canonical_string(/* with_prefix */ true);

        let package_path = path.join(&relative_package_path);
        fs::create_dir_all(&package_path)?;
        for (m_name, module) in package.serialized_module_map() {
            let mut file = fs::File::create(
                package_path
                    .join(m_name)
                    .with_extension(MOVE_COMPILED_EXTENSION),
            )?;
            file.write_all(module)?;
        }

        dependencies.insert(*original_id, PathBuf::from(relative_package_path));
        linkage.insert(*original_id, pkg_info.clone());
        type_origins.insert(*original_id, package.type_origin_table().clone());
    }

    let package_path = path.join(
        root_package
            .id()
            .deref()
            .to_canonical_string(/* with_prefix */ true),
    );
    fs::create_dir_all(&package_path)?;
    for (m_name, module) in root_package.serialized_module_map() {
        let file_path = package_path
            .join(m_name)
            .with_extension(MOVE_COMPILED_EXTENSION);
        let mut file = fs::File::create(&file_path)?;
        file.write_all(module).with_context(|| {
            format!(
                "Unable to write module {m_name} for package {} to {}",
                root_package
                    .id()
                    .deref()
                    .to_canonical_string(/* with_prefix */ true),
                file_path.display(),
            )
        })?;
    }

    Ok(PackageSummaryMetadata {
        root_package_id: Some(root_package.id()),
        root_package_original_id: Some(root_package.original_package_id()),
        root_package_version: Some(root_package.version().value()),
        type_origins: Some(type_origins),
        dependencies: Some(dependencies),
        linkage: Some(linkage),
    })
}

/// Allocates the next free `:port` on `0.0.0.0`, beginning at `preferred` (then scans forward).
/// Used so `myso start` does not fail when default service ports are already taken (e.g. Docker on 9000).
fn resolve_listening_port(preferred: u16, label: &str) -> u16 {
    const IP: Ipv4Addr = Ipv4Addr::UNSPECIFIED;
    const MAX_ATTEMPTS: u16 = 256;
    for offset in 0..MAX_ATTEMPTS {
        let port = preferred.wrapping_add(offset);
        let addr = SocketAddr::from((IpAddr::V4(IP), port));
        if std::net::TcpListener::bind(addr).is_ok() {
            if offset > 0 {
                warn!("{label} port {preferred} is already in use; using {port} instead");
            }
            return port;
        }
    }
    let port = get_available_port();
    warn!("Could not bind {label} in port range starting at {preferred}; using {port}");
    port
}

fn ensure_bindable_socket_addr(mut addr: SocketAddr, label: &str) -> SocketAddr {
    addr.set_port(resolve_listening_port(addr.port(), label));
    addr
}

/// Allocates the next free `:port` on `0.0.0.0`, beginning at `*next_port` (then increments the
/// cursor). Used so `myso start` does not fail when preferred metrics ports are already taken.
fn bind_next_auxiliary_metrics_addr(next_port: &mut u16) -> SocketAddr {
    const IP: Ipv4Addr = Ipv4Addr::UNSPECIFIED;
    const MAX_ATTEMPTS: u16 = 256;
    let start = *next_port;
    for offset in 0..MAX_ATTEMPTS {
        let port = start.wrapping_add(offset);
        let addr = SocketAddr::from((IpAddr::V4(IP), port));
        if std::net::TcpListener::bind(addr).is_ok() {
            *next_port = port.wrapping_add(1);
            return addr;
        }
    }
    let port = get_available_port();
    *next_port = port.wrapping_add(1);
    SocketAddr::from((IpAddr::V4(IP), port))
}

/// Parse the input string into a SocketAddr, with a default port if none is provided.
pub fn parse_host_port(
    input: String,
    default_port_if_missing: u16,
) -> Result<SocketAddr, AddrParseError> {
    let default_host = "0.0.0.0";
    let mut input = input;
    if input.contains("localhost") {
        input = input.replace("localhost", "127.0.0.1");
    }
    if input.contains(':') {
        input.parse::<SocketAddr>()
    } else if input.contains('.') {
        format!("{input}:{default_port_if_missing}").parse::<SocketAddr>()
    } else if input.is_empty() {
        format!("{default_host}:{default_port_if_missing}").parse::<SocketAddr>()
    } else if !input.is_empty() {
        format!("{default_host}:{input}").parse::<SocketAddr>()
    } else {
        format!("{default_host}:{default_port_if_missing}").parse::<SocketAddr>()
    }
}

/// Get the replay node representing a specific chain (e.g., testnet, mainnet, or custom)
/// from a given wallet context contining chain identifier string.
pub async fn get_replay_node(
    context: &WalletContext,
) -> Result<myso_data_store::Node, anyhow::Error> {
    let chain_id = context.grpc_client()?.get_chain_identifier().await?;
    let err_msg = format!(
        "'{chain_id}' chain identifier is not supported for replay -- only testnet and mainnet are supported currently"
    );
    Ok(match chain_id.chain() {
        Chain::Mainnet => myso_data_store::Node::Mainnet,
        Chain::Testnet => myso_data_store::Node::Testnet,
        Chain::Unknown => bail!(err_msg),
    })
}

/// Converts a socket address to a Url by setting the scheme to HTTP.
fn socket_addr_to_url(addr: SocketAddr) -> Result<Url, anyhow::Error> {
    let ip = normalize_bind_addr(addr);
    Url::parse(&format!("http://{ip}:{}", addr.port()))
        .with_context(|| format!("Failed to parse {addr} into a Url"))
}

/// Resolves an unspecified ip address to a localhost IP address. Particularly on Windows, clients
/// cannot connect to 0.0.0.0 addresses.
fn normalize_bind_addr(addr: SocketAddr) -> IpAddr {
    match addr.ip() {
        IpAddr::V4(v4) if v4.is_unspecified() => IpAddr::V4(Ipv4Addr::LOCALHOST),
        IpAddr::V6(v6) if v6.is_unspecified() => IpAddr::V6(Ipv6Addr::LOCALHOST),
        ip => ip,
    }
}

/// Local client setup previously inlined under `--force-regenesis`.
///
/// Creates `client.yaml` only when it is missing. The `~/.myso` RPC update stays
/// limited to ephemeral regenesis, whose node is not the persisted config dir.
async fn prepare_localnet_client(
    swarm: &mut Swarm,
    config_dir: &Path,
    fullnode_rpc_url: &str,
    force_regenesis: bool,
    with_mydata: bool,
    with_faucet: bool,
) -> anyhow::Result<()> {
    if force_regenesis && myso_config_dir()?.join(MYSO_CLIENT_CONFIG).exists() {
        let _ = update_wallet_config_rpc(myso_config_dir()?, fullnode_rpc_url.to_string()).await?;
    }

    if with_mydata && !config_dir.join(MYSO_CLIENT_CONFIG).is_file() {
        crate::local_mydata::ensure_regenesis_client_config(swarm, config_dir, fullnode_rpc_url)
            .await?;
    }

    if with_faucet && !config_dir.join(MYSO_CLIENT_CONFIG).is_file() {
        let kp = swarm.config_mut().account_keys.swap_remove(0);
        let keystore_path = config_dir.join(MYSO_KEYSTORE_FILENAME);
        let mut keystore = Keystore::from(FileBasedKeystore::load_or_create(&keystore_path)?);
        let address: MySoAddress = kp.public().into();
        keystore.import(None, MySoKeyPair::Ed25519(kp)).await?;

        MySoClientConfig {
            keystore,
            external_keys: None,
            envs: vec![MySoEnv {
                alias: "localnet".to_string(),
                rpc: fullnode_rpc_url.to_string(),
                ws: None,
                basic_auth: None,
                chain_id: None,
            }],
            active_address: Some(address),
            active_env: Some("localnet".to_string()),
        }
        .persisted(config_dir.join(MYSO_CLIENT_CONFIG).as_path())
        .save()?;
    }

    Ok(())
}

async fn update_wallet_config_rpc(
    config_dir: PathBuf,
    fullnode_rpc_url: String,
) -> anyhow::Result<WalletContext, anyhow::Error> {
    let mut wallet_context = create_wallet_context(
        FaucetConfig::default().wallet_client_timeout_secs,
        config_dir.clone(),
    )
    .await?;
    if let Some(env) = wallet_context
        .config
        .envs
        .iter_mut()
        .find(|env| env.alias == "localnet")
    {
        env.rpc = fullnode_rpc_url;
    }
    wallet_context.config.save()?;

    Ok(wallet_context)
}
