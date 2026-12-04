//! The programs of the tutorial in `docs/manual/tutorial.md` (`examples/tutorial`): each one builds, and the ones that
//! name results are run in the simulator and must give the values the manual states.

mod common;

use std::path::PathBuf;

fn lesson(name: &str) -> PathBuf {
    common::root()
        .join("examples/tutorial")
        .join(format!("{name}.c"))
}

/// Lessons that only have to build (they drive pins, which the simulator is not asked to judge).
#[test]
fn the_pin_lessons_build() {
    for name in ["lesson1_blink", "lesson2_button"] {
        let dir = common::scratch(name);
        if let Err(e) = common::cpic_build(&lesson(name), &dir, &[]) {
            panic!("{name} does not build:\n{e}");
        }
    }
}

#[test]
fn the_timer_lesson_counts_five_overflows_in_three_million_cycles() {
    common::check_path("lesson3_timer", &lesson("lesson3_timer"));
}

#[test]
fn the_printf_lesson_prints_what_the_manual_says() {
    common::check_path("lesson4_printf", &lesson("lesson4_printf"));
}

#[test]
fn the_data_lesson_gives_the_values_in_the_manual() {
    common::check_path("lesson5_data", &lesson("lesson5_data"));
}
