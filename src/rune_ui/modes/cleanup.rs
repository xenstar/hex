//! The Modes editor's direct cleanup provider rows (fork feature): a mode
//! whose rewrite is on can send its text to OpenRouter with the owner's own
//! key instead of a running OpenCode service. Gated by Labs › Remote
//! dictation, so the default editor is unchanged.

use rune::El;
use rune_kit::TextInput;

use super::super::Ui;
use super::super::controls::{Paint, segmented, setting_row};
use super::{FIELD_WIDTH, Selection, mode, update_mode};
use crate::desktop::i18n::tr;

/// The provider rows shown while the lab is on and this mode rewrites.
pub(super) fn rows(ui: &Ui, p: Paint, selection: Selection, show_provider: bool) -> Vec<El> {
    let Some(saved) = mode(&ui.settings, selection) else {
        return Vec::new();
    };
    let byok = saved.post_processing.cleanup_byok;
    let dashscope = ui.settings.remote_transcription.custom.provider_id == "dashscope"
        || ui.settings.remote_transcription.custom.protocol
            == crate::app_settings::CustomProtocol::DashscopeAsr;
    let cloud_label = if dashscope { "Bailian" } else { "OpenRouter" };
    let mut rows = Vec::new();
    if show_provider {
        rows.push(setting_row(
            p,
            "cleanup-provider",
            tr("Cleanup provider"),
            Some(tr(if dashscope {
                "Where the rewrite runs. Bailian uses the key saved in Remote dictation."
            } else {
                "Where the rewrite runs. OpenRouter uses the key saved in Remote dictation."
            })),
            segmented(
                p,
                "cleanup-provider-choice",
                tr("Cleanup provider"),
                &["OpenCode", cloud_label],
                usize::from(byok),
                move |ui, index| {
                    update_mode(ui, |mode| {
                        mode.post_processing.cleanup_byok = index == 1;
                    });
                },
            ),
        ));
    }
    if byok {
        rows.push(setting_row(
            p,
            "cleanup-model",
            tr("Cleanup model"),
            Some(tr(if dashscope {
                "Bailian model ID, for example qwen3.8-flash"
            } else {
                "OpenRouter model ID, for example qwen/qwen3.8-flash"
            })),
            TextInput::new(&ui.modes.editor.cleanup_model)
                .label(tr("Cleanup model"))
                .placeholder(if dashscope {
                    "qwen3.8-flash"
                } else {
                    "qwen/qwen3.8-flash"
                })
                .width(Some(FIELD_WIDTH))
                .on_edit(|ui: &mut Ui| &mut ui.modes.editor.cleanup_model)
                .build(p.k)
                .key("cleanup-model-input"),
        ));
        rows.push(setting_row(
            p,
            "cleanup-thinking",
            tr("Thinking"),
            Some(tr(
                "Let the cleanup model think before rewriting. Off is faster and recommended for dictation.",
            )),
            segmented(
                p,
                "cleanup-thinking-choice",
                tr("Thinking"),
                &["Off", "On"],
                usize::from(saved.post_processing.cleanup_thinking),
                move |ui, index| {
                    update_mode(ui, |mode| {
                        mode.post_processing.cleanup_thinking = index == 1;
                    });
                },
            ),
        ));
    }
    rows
}
