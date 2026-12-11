// Copyright (c) Mysten Labs, Inc.
// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0

use clap::Parser;
use move_cli::base::{
    self,
    test::{self, UnitTestResult},
};
use move_package_alt::schema::Environment;
use move_package_alt_compilation::build_config::BuildConfig;
use move_unit_test::{
    UnitTestingConfig, extensions::set_extension_hook, vm_test_setup::VMTestSetup,
};
use move_vm_config::runtime::VMConfig;
use move_vm_runtime::native_extensions::NativeContextExtensions;
use myso_adapter::gas_meter::MySoGasMeter;
use myso_move_build::decorate_warnings;
use myso_move_natives::{
    NativesCostTable, object_runtime::ObjectRuntime, test_scenario::InMemoryTestStore,
    transaction_context::TransactionContext,
};
use myso_package_alt::find_environment;
use myso_protocol_config::{Chain, ProtocolConfig, ProtocolVersion};
use myso_sdk::wallet_context::WalletContext;
use myso_types::{
    base_types::{MySoAddress, TxContext},
    digests::{ChainIdentifier, TransactionDigest},
    gas::{MySoGasStatus, MySoGasStatusAPI},
    gas_model::{tables::GasStatus, units_types::Gas},
    in_memory_storage::InMemoryStorage,
    metrics::LimitsMetrics,
};
use once_cell::sync::Lazy;
use std::{
    cell::RefCell,
    collections::BTreeMap,
    ops::{Deref, DerefMut},
    path::Path,
    rc::Rc,
    sync::{Arc, LazyLock},
};

// Move unit tests will halt after executing this many steps. This is a protection to avoid divergence
const TEST_GAS_PRICE: u64 = 500;

pub static MAX_UNIT_TEST_INSTRUCTIONS: LazyLock<u64> =
    LazyLock::new(|| ProtocolConfig::get_for_max_version_UNSAFE().max_tx_gas());

#[derive(Parser)]
#[group(id = "myso-move-test")]
pub struct Test {
    #[clap(flatten)]
    pub test: test::Test,
}

impl Test {
    pub async fn execute(
        self,
        path: Option<&Path>,
        mut build_config: BuildConfig,
        wallet: &WalletContext,
    ) -> anyhow::Result<UnitTestResult> {
        let compute_coverage = self.test.compute_coverage;
        if !cfg!(feature = "tracing") && compute_coverage {
            return Err(anyhow::anyhow!(
                "The --coverage flag is currently supported only in builds built with the `tracing` feature enabled. \
                Please build the MySo CLI from source with `--features tracing` to use this flag."
            ));
        }
        // save disassembly if trace execution is enabled
        let save_disassembly = self.test.trace;
        // set the default flavor to MySo if not already set by the user
        if build_config.default_flavor.is_none() {
            build_config.default_flavor = Some(move_compiler::editions::Flavor::MySo);
        }

        // find manifest file directory from a given path or (if missing) from current dir
        let rerooted_path = base::reroot_path(path)?;
        let unit_test_config = self.test.unit_test_config();

        // set the environment (this is a little janky: we get it from the manifest here, then pass
        // it as the optional argument in the build-config, which then looks it up again, but it
        // should be ok.
        let environment =
            find_environment(&rerooted_path, build_config.environment, wallet).await?;
        build_config.environment = Some(environment.name.clone());

        run_move_unit_tests(
            &rerooted_path,
            build_config,
            Some(unit_test_config),
            &environment,
            compute_coverage,
            save_disassembly,
        )
        .await
    }
}

fn chain_for_environment(environment: &Environment) -> Chain {
    ChainIdentifier::from_chain_short_id(&environment.id)
        .map(|id| id.chain())
        .unwrap_or(Chain::Unknown)
}

// Create a separate test store per-thread.
thread_local! {
    static TEST_STORE_INNER: RefCell<InMemoryStorage> = RefCell::new(InMemoryStorage::default());
}

thread_local! {
    static TEST_PROTOCOL_CONFIG: RefCell<Option<ProtocolConfig>> = const { RefCell::new(None) };
}

static TEST_STORE: Lazy<InMemoryTestStore> = Lazy::new(|| InMemoryTestStore(&TEST_STORE_INNER));

static SET_EXTENSION_HOOK: Lazy<()> =
    Lazy::new(|| set_extension_hook(Box::new(new_testing_object_and_natives_cost_runtime)));

/// This function returns a result of UnitTestResult. The outer result indicates whether it
/// successfully started running the test, and the inner result indicatests whether all tests pass.
pub async fn run_move_unit_tests(
    path: &Path,
    build_config: BuildConfig,
    config: Option<UnitTestingConfig>,
    environment: &Environment,
    compute_coverage: bool,
    save_disassembly: bool,
) -> anyhow::Result<UnitTestResult> {
    // bind the extension hook if it has not yet been done
    Lazy::force(&SET_EXTENSION_HOOK);

    let vm_test_setup = MySoVMTestSetup::for_environment(environment);
    TEST_PROTOCOL_CONFIG.with(|cell| {
        *cell.borrow_mut() = Some(vm_test_setup.protocol_config().clone());
    });

    let mut config = config.unwrap_or_else(|| {
        UnitTestingConfig::default_with_bound(Some(vm_test_setup.max_gas_budget()))
    });
    // CLI passes `gas_limit: None` when unset; move-unit-test then falls back to 1M gas, which
    // is too low for crypto-heavy packages (e.g. contra bulletproof verification).
    if config.gas_limit.is_none() {
        config.gas_limit = Some(vm_test_setup.max_gas_budget());
    }

    let result = move_cli::base::test::run_move_unit_tests::<myso_package_alt::MySoFlavor, _, _>(
        path,
        build_config,
        UnitTestingConfig {
            report_stacktrace_on_abort: true,
            ..config
        },
        vm_test_setup,
        compute_coverage,
        save_disassembly,
        &mut std::io::stdout(),
    )
    .await;

    result.map(|(test_result, warning_diags)| {
        if test_result == UnitTestResult::Success
            && let Some(diags) = warning_diags
        {
            decorate_warnings(diags, None);
        }
        test_result
    })
}

fn new_testing_object_and_natives_cost_runtime(ext: &mut NativeContextExtensions) {
    // Use a throwaway metrics registry for testing.
    let registry = prometheus::Registry::new();
    let metrics = Arc::new(LimitsMetrics::new(&registry));
    let store = Lazy::force(&TEST_STORE);
    let protocol_config = TEST_PROTOCOL_CONFIG.with(|cell| {
        cell.borrow()
            .clone()
            .unwrap_or_else(ProtocolConfig::get_for_max_version_UNSAFE)
    });
    let protocol_config_leak: &'static ProtocolConfig =
        Box::leak(Box::new(protocol_config.clone()));

    ext.add(ObjectRuntime::new(
        store,
        BTreeMap::new(),
        false,
        protocol_config_leak,
        metrics,
        0, // epoch id
    ));
    ext.add(NativesCostTable::from_protocol_config(&protocol_config));
    let tx_context = TxContext::new_from_components(
        &MySoAddress::ZERO,
        &TransactionDigest::default(),
        &0,
        0,
        0,
        0,
        0,
        None,
        &protocol_config,
    );
    ext.add(TransactionContext::new_for_testing(Rc::new(RefCell::new(
        tx_context,
    ))));
    ext.add(store);
}

pub struct MySoVMTestSetup {
    gas_price: u64,
    reference_gas_price: u64,
    protocol_config: ProtocolConfig,
    native_function_table: move_vm_runtime::native_functions::NativeFunctionTable,
}

impl Default for MySoVMTestSetup {
    fn default() -> Self {
        Self::new()
    }
}

impl MySoVMTestSetup {
    pub fn new() -> Self {
        Self::for_chain(Chain::Unknown)
    }

    pub fn for_environment(environment: &Environment) -> Self {
        Self::for_chain(chain_for_environment(environment))
    }

    fn for_chain(chain: Chain) -> Self {
        let protocol_config = ProtocolConfig::get_for_version(ProtocolVersion::MAX, chain);
        let native_function_table =
            myso_move_natives::all_natives(/* silent */ false, &protocol_config);
        Self {
            gas_price: TEST_GAS_PRICE,
            reference_gas_price: TEST_GAS_PRICE,
            protocol_config,
            native_function_table,
        }
    }

    pub fn max_gas_budget(&self) -> u64 {
        self.protocol_config.max_tx_gas()
    }

    pub fn protocol_config(&self) -> &ProtocolConfig {
        &self.protocol_config
    }
}

impl VMTestSetup for MySoVMTestSetup {
    type Meter<'a> = MySoGasMeter<MySoGasStatusTestWrapper>;

    fn new_meter<'a>(&'a self, execution_bound: Option<u64>) -> Self::Meter<'a> {
        MySoGasMeter(MySoGasStatusTestWrapper(
            MySoGasStatus::new(
                execution_bound.unwrap_or(*MAX_UNIT_TEST_INSTRUCTIONS),
                self.gas_price,
                self.reference_gas_price,
                &self.protocol_config,
            )
            .unwrap(),
        ))
    }

    fn used_gas<'a>(&'a self, execution_bound: u64, meter: Self::Meter<'a>) -> u64 {
        let gas_status = &meter.0;
        Gas::new(execution_bound)
            .checked_sub(gas_status.remaining_gas())
            .unwrap()
            .into()
    }

    fn vm_config(&self) -> VMConfig {
        myso_adapter::adapter::vm_config(&self.protocol_config)
    }

    fn native_function_table(&self) -> move_vm_runtime::native_functions::NativeFunctionTable {
        self.native_function_table.clone()
    }
}

// Massaging to get traits to line up.
pub struct MySoGasStatusTestWrapper(MySoGasStatus);

impl Deref for MySoGasStatusTestWrapper {
    type Target = GasStatus;

    fn deref(&self) -> &Self::Target {
        self.0.move_gas_status()
    }
}

impl DerefMut for MySoGasStatusTestWrapper {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.0.move_gas_status_mut()
    }
}
