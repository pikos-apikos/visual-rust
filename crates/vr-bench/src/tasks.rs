#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    GreenfieldBasics,
    BorrowScopeRefactor,
    LifetimeTraitBounds,
    IteratorClosureBugfix,
    AsyncChannelConcurrency,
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
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BenchTask {
    pub id: &'static str,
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
    ($id:literal, $cat:expr) => {
        BenchTask {
            id: $id,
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
    embed_task!("gb_01_clamp_sum", Category::GreenfieldBasics),
    embed_task!("gb_02_grade_bucket", Category::GreenfieldBasics),
    embed_task!("bs_01_ledger_transfer", Category::BorrowScopeRefactor),
    embed_task!("bs_02_buffer_stats", Category::BorrowScopeRefactor),
    embed_task!("lt_01_longest_slice", Category::LifetimeTraitBounds),
    embed_task!("lt_02_container_pop", Category::LifetimeTraitBounds),
    embed_task!("ic_01_positive_squares", Category::IteratorClosureBugfix),
    embed_task!("ic_02_count_matching", Category::IteratorClosureBugfix),
    embed_task!("ac_01_channel_worker", Category::AsyncChannelConcurrency),
    embed_task!("ac_02_async_receipt", Category::AsyncChannelConcurrency),
];

#[must_use]
pub fn find_task(id: &str) -> Option<&'static BenchTask> {
    TASKS.iter().find(|t| t.id == id)
}
