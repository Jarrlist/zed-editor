use std::ops::Range;

use editor::{display_map::DisplayRow, DisplayPoint, Inlay, MultiBufferOffset, ToOffset, ToPoint};
use gpui::{Context, Window};
use multi_buffer::MultiBufferRow;
use project::{InlayHint, InlayHintLabel, InlayId, ResolveState};

use crate::{state::Operator, Vim};

#[derive(Clone, Debug)]
pub struct HelixJumpToWordState {
    pub(crate) labels: Vec<(Range<MultiBufferOffset>, String)>,
    pub(crate) current_input: String,
    pub(crate) inlay_ids: Vec<InlayId>,
}

impl HelixJumpToWordState {
    pub fn new() -> Self {
        Self {
            labels: Vec::new(),
            current_input: String::new(),
            inlay_ids: Vec::new(),
        }
    }
}

pub fn generate_labels(count: usize) -> Vec<String> {
    let alphabet = "abcdefghijklmnopqrstuvwxyz";
    let mut labels = Vec::with_capacity(count);
    
    for c1 in alphabet.chars() {
        for c2 in alphabet.chars() {
            labels.push(format!("{}{}", c1, c2));
            if labels.len() >= count {
                return labels;
            }
        }
    }
    
    labels
}

impl Vim {
    pub fn start_helix_jump_to_word(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut words: Vec<Range<MultiBufferOffset>> = Vec::new();
        
        self.update_editor(cx, |_, editor, cx| {
            let snapshot = editor.display_snapshot(cx);
            let scroll_position = editor.scroll_position(cx);
            let start_row = scroll_position.y as u32;
            let visible_count = editor.visible_line_count().unwrap_or(snapshot.max_point().row().0 as f64) as u32;
            let end_row = start_row + visible_count + 1;
            
            let visible_range = start_row..end_row;
            let buffer_snapshot = snapshot.buffer_snapshot();
            
            for row in visible_range {
                if row > snapshot.max_point().row().0 { break; }
                let display_point_start = DisplayPoint::new(DisplayRow(row), 0);
                let point_start = display_point_start.to_point(&snapshot);
                let offset_start = point_start.to_offset(buffer_snapshot);
                
                let line_len = buffer_snapshot.line_len(MultiBufferRow(point_start.row));
                let point_end = language::Point::new(point_start.row, line_len);
                let offset_end = point_end.to_offset(buffer_snapshot);
                
                if offset_end <= offset_start { continue; }

                let text = buffer_snapshot.text_for_range(offset_start..offset_end).collect::<String>();
                
                let mut in_word = false;
                let mut word_start_idx = 0;
                
                for (idx, c) in text.char_indices() {
                    let is_word_char = c.is_alphanumeric() || c == '_';
                    if is_word_char {
                        if !in_word {
                            in_word = true;
                            word_start_idx = idx;
                        }
                    } else {
                        if in_word {
                            in_word = false;
                            if idx - word_start_idx >= 2 {
                                words.push(MultiBufferOffset(offset_start.0 + word_start_idx) .. MultiBufferOffset(offset_start.0 + idx));
                            }
                        }
                    }
                }
                if in_word {
                    if text.len() - word_start_idx >= 2 {
                         words.push(MultiBufferOffset(offset_start.0 + word_start_idx) .. MultiBufferOffset(offset_start.0 + text.len()));
                    }
                }
            }
        });
        
        if words.is_empty() {
            self.clear_operator(window, cx);
            return;
        }

        let labels = generate_labels(words.len());
        let mut jump_state = HelixJumpToWordState {
            labels: words.into_iter().zip(labels.into_iter()).collect(),
            current_input: String::new(),
            inlay_ids: Vec::new(),
        };

        // Render Inlays
        let mut inlay_ids = Vec::new();
        self.update_editor(cx, |_, editor, cx| {
             let buffer = editor.buffer().read(cx).snapshot(cx);
             let mut hints = Vec::new();
             
             for (idx, (range, label)) in jump_state.labels.iter().enumerate() {
                 let anchor = buffer.anchor_before(range.start);
                 let id = InlayId::Helix(idx);
                 inlay_ids.push(id);
                 
                 let hint = InlayHint {
                     position: language::Anchor::MIN,
                     label: InlayHintLabel::String(label.clone()),
                     kind: None,
                     padding_left: false,
                     padding_right: false,
                     tooltip: None,
                     resolve_state: ResolveState::Resolved,
                 };
                 hints.push(Inlay::hint(id, anchor, &hint));
             }
             
             editor.splice_inlays(&[], hints, cx);
        });
        
        jump_state.inlay_ids = inlay_ids;
        
        Vim::update_globals(cx, |globals, _| {
            globals.active_helix_jump = Some(jump_state);
        });
        
        self.push_operator(Operator::HelixJumpToWord, window, cx);
    }
    
    pub fn helix_jump_to_word(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let mut jump_state = if let Some(state) = Vim::globals(cx).active_helix_jump.clone() {
            state
        } else {
            self.clear_operator(window, cx);
            return;
        };
        
        jump_state.current_input.push_str(text);
        
        Vim::update_globals(cx, |globals, _| {
            globals.active_helix_jump = Some(jump_state.clone());
        });

        if jump_state.current_input.len() >= 2 {
            if let Some((range, _)) = jump_state.labels.iter().find(|(_, label)| label == &jump_state.current_input) {
                self.update_editor(cx, |_, editor, cx| {
                     let buffer = editor.buffer().read(cx).snapshot(cx);
                     let point = buffer.offset_to_point(range.start);
                     editor.change_selections(Default::default(), window, cx, |s| {
                         s.select_ranges(vec![point..point]);
                     });
                });
            }
            
            self.clear_helix_jump_state(window, cx);
        }
    }
    
    pub fn clear_helix_jump_state(&mut self, window: &mut Window, cx: &mut Context<Self>) {
         let mut inlay_ids = Vec::new();
         Vim::update_globals(cx, |globals, _| {
             if let Some(state) = globals.active_helix_jump.take() {
                 inlay_ids = state.inlay_ids;
             }
         });
         
         if !inlay_ids.is_empty() {
             self.update_editor(cx, |_, editor, cx| {
                 editor.splice_inlays(&inlay_ids, Vec::new(), cx);
             });
         }
         
         self.clear_operator(window, cx);
    }
}

#[cfg(test)]
mod test {
    use crate::{state::Mode, test::VimTestContext, VimAddon};
    
    #[gpui::test]
    async fn test_helix_jump_to_word(cx: &mut gpui::TestAppContext) {
        let mut cx = VimTestContext::new(cx, true).await;
        cx.enable_helix();

        cx.set_state("ˇone two three", Mode::HelixNormal);

        cx.run_until_parked();

        // Trigger jump mode
        cx.update_editor(|_, window, cx| {
            window.dispatch_action(Box::new(crate::helix::PushHelixJumpToWord), cx);
        });

        // Verify inlays are present
        cx.update(|_window, cx| {
            let globals = crate::Vim::globals(cx);
            assert!(globals.active_helix_jump.is_some());
            let state = globals.active_helix_jump.as_ref().unwrap();
            assert_eq!(state.labels.len(), 3); // one, two, three
            assert_eq!(state.labels[0].1, "aa");
            assert_eq!(state.labels[1].1, "ab");
            assert_eq!(state.labels[2].1, "ac");
        });

        // Type label for "two" (ab)
        cx.simulate_keystrokes("a b");

        // Verify cursor moved
        cx.assert_state("one ˇtwo three", Mode::HelixNormal);
        
        // Verify state cleared
        cx.update(|_window, cx| {
             let globals = crate::Vim::globals(cx);
             assert!(globals.active_helix_jump.is_none());
        });
    }
}