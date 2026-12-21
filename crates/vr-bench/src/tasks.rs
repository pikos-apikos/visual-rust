#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum TaskSuite {
    PilotV01,
    HardV02,
}

impl TaskSuite {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::PilotV01 => "pilot-v0.1",
            Self::HardV02 => "hard-v0.2",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SuiteFilter {
    PilotV01,
    HardV02,
    All,
}

impl SuiteFilter {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::PilotV01 => "pilot-v0.1",
            Self::HardV02 => "hard-v0.2",
            Self::All => "all",
        }
    }

    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "pilot-v0.1" => Some(Self::PilotV01),
            "hard-v0.2" => Some(Self::HardV02),
            "all" => Some(Self::All),
            _ => None,
        }
    }

    #[must_use]
    pub const fn matches(self, suite: TaskSuite) -> bool {
        match self {
            Self::PilotV01 => matches!(suite, TaskSuite::PilotV01),
            Self::HardV02 => matches!(suite, TaskSuite::HardV02),
            Self::All => true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    GreenfieldBasics,
    BorrowScopeRefactor,
    LifetimeTraitBounds,
    IteratorClosureBugfix,
    AsyncChannelConcurrency,
    HardBorrowLifetimes,
    HardStateMachines,
    HardClosuresErrors,
    HardTraitsContainers,
    HardRecursiveLedger,
}

impl Category {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::GreenfieldBasics => "greenfield_basics",
            Self::BorrowScopeRefactor => "borrow_scope_refactor",
            Self::LifetimeTraitBounds => "lifetime_trait_bounds",
            Self::IteratorClosureBugfix => "iterator_closure_bugfix",
            Self::AsyncChannelConcurrency => "async_channel_concurrency",
            Self::HardBorrowLifetimes => "hard_borrow_lifetimes",
            Self::HardStateMachines => "hard_state_machines",
            Self::HardClosuresErrors => "hard_closures_errors",
            Self::HardTraitsContainers => "hard_traits_containers",
            Self::HardRecursiveLedger => "hard_recursive_ledger",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BenchTask {
    pub id: &'static str,
    pub suite: TaskSuite,
    pub category: Category,
    pub spec: &'static str,
    pub edit_spec: &'static str,
    pub tests_rs: &'static str,
    pub edit_tests_rs: &'static str,
    pub solution_rs: &'static str,
    pub solution_vr: &'static str,
    pub edit_solution_rs: &'static str,
    pub edit_solution_vr: &'static str,
}

macro_rules! embed_task {
    ($id:literal, $suite:expr, $cat:expr) => {
        BenchTask {
            id: $id,
            suite: $suite,
            category: $cat,
            spec: include_str!(concat!("../tasks/", $id, "/spec.md")),
            edit_spec: include_str!(concat!("../tasks/", $id, "/edit_spec.md")),
            tests_rs: include_str!(concat!("../tasks/", $id, "/tests.rs")),
            edit_tests_rs: include_str!(concat!("../tasks/", $id, "/edit_tests.rs")),
            solution_rs: include_str!(concat!("../tasks/", $id, "/solution.rs")),
            solution_vr: include_str!(concat!("../tasks/", $id, "/solution.vr")),
            edit_solution_rs: include_str!(concat!("../tasks/", $id, "/edit_solution.rs")),
            edit_solution_vr: include_str!(concat!("../tasks/", $id, "/edit_solution.vr")),
        }
    };
}

pub const TASKS: &[BenchTask] = &[
    // Pilot v0.1 (10 tasks)
    embed_task!(
        "gb_01_clamp_sum",
        TaskSuite::PilotV01,
        Category::GreenfieldBasics
    ),
    embed_task!(
        "gb_02_grade_bucket",
        TaskSuite::PilotV01,
        Category::GreenfieldBasics
    ),
    embed_task!(
        "bs_01_ledger_transfer",
        TaskSuite::PilotV01,
        Category::BorrowScopeRefactor
    ),
    embed_task!(
        "bs_02_buffer_stats",
        TaskSuite::PilotV01,
        Category::BorrowScopeRefactor
    ),
    embed_task!(
        "lt_01_longest_slice",
        TaskSuite::PilotV01,
        Category::LifetimeTraitBounds
    ),
    embed_task!(
        "lt_02_container_pop",
        TaskSuite::PilotV01,
        Category::LifetimeTraitBounds
    ),
    embed_task!(
        "ic_01_positive_squares",
        TaskSuite::PilotV01,
        Category::IteratorClosureBugfix
    ),
    embed_task!(
        "ic_02_count_matching",
        TaskSuite::PilotV01,
        Category::IteratorClosureBugfix
    ),
    embed_task!(
        "ac_01_channel_worker",
        TaskSuite::PilotV01,
        Category::AsyncChannelConcurrency
    ),
    embed_task!(
        "ac_02_async_receipt",
        TaskSuite::PilotV01,
        Category::AsyncChannelConcurrency
    ),
    // Hard Suite v0.2 (10 tasks)
    embed_task!(
        "h01_scope_reborrow_conflict",
        TaskSuite::HardV02,
        Category::HardBorrowLifetimes
    ),
    embed_task!(
        "h02_dual_lifetime_slices",
        TaskSuite::HardV02,
        Category::HardBorrowLifetimes
    ),
    embed_task!(
        "h03_frame_machine_whilelet",
        TaskSuite::HardV02,
        Category::HardStateMachines
    ),
    embed_task!(
        "h04_closure_iterator_accumulator",
        TaskSuite::HardV02,
        Category::HardClosuresErrors
    ),
    embed_task!(
        "h05_trait_assoc_state_machine",
        TaskSuite::HardV02,
        Category::HardTraitsContainers
    ),
    embed_task!(
        "h06_error_pipeline_enum",
        TaskSuite::HardV02,
        Category::HardClosuresErrors
    ),
    embed_task!(
        "h07_nested_grid_refactor",
        TaskSuite::HardV02,
        Category::HardStateMachines
    ),
    embed_task!(
        "h08_generic_bag_ownership",
        TaskSuite::HardV02,
        Category::HardTraitsContainers
    ),
    embed_task!(
        "h09_recursive_expr_eval",
        TaskSuite::HardV02,
        Category::HardRecursiveLedger
    ),
    embed_task!(
        "h10_ledger_sliding_window",
        TaskSuite::HardV02,
        Category::HardRecursiveLedger
    ),
];

#[must_use]
pub fn find_task(id: &str) -> Option<&'static BenchTask> {
    TASKS.iter().find(|t| t.id == id)
}

#[must_use]
pub fn tasks_for_suite(suite: SuiteFilter) -> Vec<&'static BenchTask> {
    TASKS.iter().filter(|t| suite.matches(t.suite)).collect()
}

#[must_use]
pub fn task_ids_for_suite(suite: SuiteFilter) -> Vec<String> {
    tasks_for_suite(suite)
        .into_iter()
        .map(|t| t.id.to_string())
        .collect()
}
