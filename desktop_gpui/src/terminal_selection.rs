//! Local terminal selection and copy snapshots for the exact visible grid.

use super::{TerminalPointerSample, TerminalTabContextTarget};
use crate::vt_screen::{VtScreen, VtWordSelection};

/// VT screen selection is a visible-row selection, not a shell command and
/// not scrollback. Keeping a text snapshot prevents later Host redraws from
/// silently changing what Copy means; a changed Host read cursor invalidates
/// it. Double-click selections additionally bind a physical word range to\n/// the exact VT view revision.
#[derive(Debug, Clone)]
pub struct TerminalLineSelection {
    target: TerminalTabContextTarget,
    output_cursor: Option<u64>,
    rows: Vec<String>,
    anchor_row: usize,
    current_row: usize,
    dragging: bool,
    word: Option<VtWordSelection>,
    cell_range: Option<AlacrittyCellRange>,
    captured_text: Option<String>,
    screen_stamp: Option<(u64, usize, (u16,u16))>,
    /// Select All covers the history too, so scrolling keeps it.
    whole_buffer: bool,
    #[cfg(feature = "ghostty-vt-experiment")]
    native_range: Option<NativePointerRange>,
}

impl TerminalLineSelection {
    pub fn begin(
        target: TerminalTabContextTarget,
        output_cursor: Option<u64>,
        rows: Vec<String>,
        row: usize,
    ) -> Option<Self> {
        if rows.is_empty()
            || rows.len() > 200
            || row >= rows.len()
            || rows.iter().any(|text| text.len() > 4096)
        {
            return None;
        }
        let captured = rows[row].trim_end_matches(' ').to_owned();
        Some(Self {
            target,
            output_cursor,
            rows,
            anchor_row: row,
            current_row: row,
            dragging: true,
            word: None,
            cell_range: None,
            captured_text: (!captured.is_empty()).then_some(captured),
            screen_stamp: None,
            whole_buffer: false,
            #[cfg(feature = "ghostty-vt-experiment")]
            native_range: None,
        })
    }

    /// Bind visible row copies to the exact backend revision, viewport and
    /// geometry, not merely the Host output cursor (which can stay unchanged
    /// across an engine fallback or a local resize).
    pub fn begin_on_screen(target: TerminalTabContextTarget, output_cursor: Option<u64>, screen: &VtScreen, row: usize) -> Option<Self> {
        let rows = screen.styled_rows().into_iter().map(|row| row.text).collect();
        let revision = screen.search_revision();
        let offset = screen.scrollback_offset();
        if screen.search_revision() != revision { return None; }
        let mut selection = Self::begin(target, output_cursor, rows, row)?;
        selection.screen_stamp = Some((revision, offset, screen.dimensions()));
        Some(selection)
    }

    /// Triple-click selects the entire visible row immediately.
    pub fn begin_line(target: TerminalTabContextTarget, output_cursor: Option<u64>, screen: &VtScreen, row: usize) -> Option<Self> {
        let mut selection = Self::begin_on_screen(target, output_cursor, screen, row)?;
        selection.finish();
        Some(selection)
    }

    /// Select everything the terminal still holds, history included.
    pub fn select_all(target: TerminalTabContextTarget, output_cursor: Option<u64>, screen: &VtScreen) -> Option<Self> {
        let text = screen.buffer_text();
        if text.is_empty() { return None; }
        Some(Self {
            target,
            output_cursor,
            rows: Vec::new(),
            anchor_row: 0,
            current_row: usize::from(screen.dimensions().0).saturating_sub(1),
            dragging: false,
            word: None,
            cell_range: None,
            captured_text: Some(text),
            screen_stamp: Some((screen.search_revision(), screen.scrollback_offset(), screen.dimensions())),
            whole_buffer: true,
            #[cfg(feature = "ghostty-vt-experiment")]
            native_range: None,
        })
    }

    pub fn is_whole_buffer(&self) -> bool {
        self.whole_buffer
    }

    pub fn belongs_to_target(&self, target: &TerminalTabContextTarget) -> bool {
        self.target == *target
    }

    pub fn is_current(&self, target: &TerminalTabContextTarget, cursor: Option<u64>) -> bool {
        self.target == *target && self.output_cursor == cursor
    }

    pub fn begin_word(target:TerminalTabContextTarget,output_cursor:Option<u64>,screen:&VtScreen,row:usize,column:u16,separators:Option<&str>)->Option<Self>{
        let word=screen.word_at_visible_cell(row,column,separators)?;
        let captured = (!word.text.is_empty()).then(|| word.text.clone());
        Some(Self{target,output_cursor,rows:Vec::new(),anchor_row:row,current_row:row,dragging:true,word:Some(word),cell_range:None,captured_text:captured,screen_stamp:None,whole_buffer:false,#[cfg(feature = "ghostty-vt-experiment")] native_range:None})
    }

    pub fn is_current_on_screen(&self,target:&TerminalTabContextTarget,cursor:Option<u64>,screen:&VtScreen)->bool{
        self.is_current(target,cursor) && self.word.as_ref().is_none_or(|word|word.matches_screen(screen))
            && self.screen_stamp.is_none_or(|(revision,offset,dimensions)| (self.whole_buffer || offset==screen.scrollback_offset()) && dimensions==screen.dimensions() && revision==screen.search_revision())
    }

    /// Whether the user actually made a selection (dragged across cells,
    /// double-clicked a word, or selected rows) rather than a bare focus click.
    pub fn has_explicit_selection(&self) -> bool {
        if self.word.is_some() {
            return true;
        }
        if let Some(cell) = &self.cell_range {
            return cell.dragged;
        }
        #[cfg(feature = "ghostty-vt-experiment")]
        if let Some(native) = &self.native_range {
            return native.dragged;
        }
        true
    }

    pub fn word_columns(&self,row:usize)->Option<std::ops::Range<u16>>{
        #[cfg(feature = "ghostty-vt-experiment")]
        if let Some(native)=&self.native_range { return native.dragged.then(|| native.columns_at(row)).flatten(); }
        if let Some(cell) = &self.cell_range {
            return cell.dragged.then(|| cell.columns_at(row)).flatten();
        }
        self.word.as_ref()?.columns_at(row)
    }

    /// Start a cell-accurate drag gesture on both Ghostty and Alacritty.
    pub fn begin_pointer(target:TerminalTabContextTarget, cursor:Option<u64>, screen:&VtScreen, row:usize, column:u16, rectangle:bool)->Option<Self>{
        #[cfg(feature = "ghostty-vt-experiment")]
        if screen.uses_ghostty() {
            let dimensions = screen.dimensions();
            if row>=usize::from(dimensions.0) || column>=dimensions.1 { return None; }
            let revision=screen.search_revision();
            let top=screen.ghostty_viewport_top()?;
            let offset=screen.scrollback_offset();
            if revision!=screen.search_revision(){return None;}
            let point=(top.checked_add(row as u32)?,column);
            return Some(Self{
                target,output_cursor:cursor,rows:Vec::new(),anchor_row:row,current_row:row,
                dragging:true,word:None,cell_range:None,captured_text:None,
                screen_stamp:Some((revision,offset,dimensions)),whole_buffer:false,
                native_range:Some(NativePointerRange{anchor:point,current:point,top,columns:dimensions.1,rectangle,dragged:false,edge_scroll:None}),
            });
        }
        let styled_rows = screen.styled_rows();
        let dimensions = screen.dimensions();
        if styled_rows.is_empty()
            || styled_rows.len() > 200
            || row >= styled_rows.len()
            || dimensions.1 == 0
            || styled_rows.iter().any(|r| r.text.len() > 4096)
        {
            return None;
        }
        let revision = screen.search_revision();
        let offset = screen.scrollback_offset();
        if screen.search_revision() != revision { return None; }
        let col = column.min(dimensions.1.saturating_sub(1));
        let wraps = (0..styled_rows.len())
            .map(|r| screen.visible_line_wraps(r))
            .collect::<Vec<_>>();
        let rows_text = styled_rows.iter().map(|r| r.text.clone()).collect();
        let cell_rows = styled_rows
            .into_iter()
            .map(|r| AlacrittyRowSnapshot {
                text: r.text,
                cells: r
                    .cells
                    .into_iter()
                    .map(|c| (c.column, c.width, c.range))
                    .collect(),
            })
            .collect();
        Some(Self {
            target,
            output_cursor: cursor,
            rows: rows_text,
            anchor_row: row,
            current_row: row,
            dragging: true,
            word: None,
            cell_range: Some(AlacrittyCellRange {
                anchor_row: row,
                anchor_col: col,
                current_row: row,
                current_col: col,
                columns: dimensions.1,
                rectangle,
                dragged: false,
                rows: cell_rows,
                wraps,
            }),
            captured_text: None,
            screen_stamp: Some((revision, offset, dimensions)),
            whole_buffer: false,
            #[cfg(feature = "ghostty-vt-experiment")]
            native_range: None,
        })
    }

    /// Only the original tab and unchanged grid may extend a gesture.
    /// Scrolling may change viewport top; the anchor remains absolute.
    pub fn extend_pointer(&mut self,target:&TerminalTabContextTarget,cursor:Option<u64>,screen:&VtScreen,row:usize,column:u16)->bool{
        #[cfg(feature = "ghostty-vt-experiment")]
        if self.native_range.is_some() {
            let Some((revision,_,dimensions))=self.screen_stamp else{return false;};
            if !self.dragging || !self.is_current(target,cursor) || revision!=screen.search_revision()
                || dimensions!=screen.dimensions() || row>=usize::from(dimensions.0) || column>=dimensions.1 {return false;}
            let Some(top)=screen.ghostty_viewport_top() else{return false;};
            let offset=screen.scrollback_offset();
            if revision!=screen.search_revision(){return false;}
            let Some(y)=top.checked_add(row as u32) else{return false;};
            let range=self.native_range.as_mut().unwrap();
            let changed=range.current!=(y,column)||range.top!=top;
            if (y, column) != range.anchor {
                range.dragged = true;
            }
            range.current=(y,column);range.top=top;
            self.screen_stamp=Some((revision,offset,dimensions));
            if range.dragged {
                if let Some(text) = screen.ghostty_copy_absolute(range.anchor, range.current, range.rectangle) {
                    if !text.is_empty() {
                        self.captured_text = Some(text);
                    }
                }
            }
            return changed;
        }
        if self.cell_range.is_some() {
            if !self.dragging || !self.is_current_on_screen(target, cursor, screen) {
                return false;
            }
            let Some(cell) = self.cell_range.as_mut() else { return false; };
            if row >= cell.rows.len() || cell.columns == 0 {
                return false;
            }
            let col = column.min(cell.columns.saturating_sub(1));
            let changed = cell.current_row != row || cell.current_col != col;
            if row != cell.anchor_row || col != cell.anchor_col {
                cell.dragged = true;
            }
            cell.current_row = row;
            cell.current_col = col;
            self.current_row = row;
            if cell.dragged {
                let text = cell.extract_text();
                self.captured_text = (!text.is_empty()).then_some(text);
            }
            return changed;
        }
        let _=column;
        let changed = self.is_current_on_screen(target,cursor,screen)&&self.extend(row);
        if changed {
            let text = self.selected_text();
            self.captured_text = (!text.is_empty()).then_some(text);
        }
        changed
    }

    /// Arm continuous scroll only on an actual drag at the outer half of
    /// the first/last visible cell row. Ordinary clicks never start a timer.
    pub fn update_drag_edge(&mut self,target:&TerminalTabContextTarget,cursor:Option<u64>,screen:&VtScreen,sample:TerminalPointerSample)->bool{
        self.clear_drag_edge();
        #[cfg(feature = "ghostty-vt-experiment")]
        if self.dragging&&self.is_native_pointer()&&self.is_current_on_screen(target,cursor,screen)&&!screen.alternate_screen(){
            let (rows,cols)=screen.dimensions();
            if sample.column>=cols||sample.row>=rows||!(0.0..1.0).contains(&sample.y_fraction){return false;}
            let lines=if sample.row==0&&sample.y_fraction<0.5{2}
                else if sample.row+1==rows&&sample.y_fraction>=0.5{-2}else{return false;};
            if (lines>0&&screen.scrollback_offset()>=screen.scrollback_available())||(lines<0&&screen.scrollback_offset()==0){return false;}
            if !self.is_current_on_screen(target,cursor,screen){return false;}
            self.native_range.as_mut().unwrap().edge_scroll=Some((lines,sample.column));
            return true;
        }
        let _=(target,cursor,screen,sample);
        false
    }

    pub fn clear_drag_edge(&mut self){
        #[cfg(feature = "ghostty-vt-experiment")]
        if let Some(range)=self.native_range.as_mut(){range.edge_scroll=None;}
    }

    /// Revalidate before every tick, including after Host output or resize.
    pub fn tick_drag_edge(&mut self,target:&TerminalTabContextTarget,cursor:Option<u64>,screen:&mut VtScreen)->bool{
        #[cfg(feature = "ghostty-vt-experiment")]
        {
            let Some((lines,column))=self.native_range.as_ref().and_then(|r|r.edge_scroll)else{return false;};
            if !self.dragging||!self.is_current_on_screen(target,cursor,screen)||screen.alternate_screen(){
                self.clear_drag_edge();return false;
            }
            if screen.scroll_ghostty_history_lines(lines)!=Some(true){
                self.clear_drag_edge();return false;
            }
            let row=if lines>0{0}else{usize::from(screen.dimensions().0.saturating_sub(1))};
            if !self.extend_pointer(target,cursor,screen,row,column){
                self.clear_drag_edge();return false;
            }
            return true;
        }
        #[cfg(not(feature = "ghostty-vt-experiment"))]
        {let _=(target,cursor,screen);false}
    }

    pub fn is_native_pointer(&self)->bool{
        #[cfg(feature = "ghostty-vt-experiment")]
        { self.native_range.is_some() }
        #[cfg(not(feature = "ghostty-vt-experiment"))]
        { false }
    }

    /// Copy through the native selection API only for the exact live grid.
    /// No native handle or cached text survives an invalidated gesture.
    pub fn selected_text_on_screen(&self,target:&TerminalTabContextTarget,cursor:Option<u64>,screen:&VtScreen)->Option<String>{
        if !self.is_current_on_screen(target,cursor,screen){return None;}
        #[cfg(feature = "ghostty-vt-experiment")]
        if let Some(range)=&self.native_range {
            return screen.ghostty_copy_absolute(range.anchor,range.current,range.rectangle);
        }
        Some(self.selected_text())
    }

    /// Copy text for the exact same tab even if subsequent PTY output arrived
    /// after the user selected text. Never crosses tabs or recycled handles.
    pub fn copyable_text(&self, target: &TerminalTabContextTarget, cursor: Option<u64>, screen: &VtScreen) -> Option<String> {
        if !self.belongs_to_target(target) || !self.has_explicit_selection() {
            return None;
        }
        if let Some(live) = self.selected_text_on_screen(target, cursor, screen) {
            if !live.is_empty() {
                return Some(live);
            }
        }
        self.captured_text.clone().filter(|text| !text.is_empty())
    }

    pub fn extend(&mut self, row: usize) -> bool {
        if self.word.is_some() || !self.dragging || row >= self.rows.len() {
            return false;
        }
        let changed = self.current_row != row;
        self.current_row = row;
        let text = self.selected_text();
        self.captured_text = (!text.is_empty()).then_some(text);
        changed
    }

    pub fn finish(&mut self) {
        self.dragging = false;
        self.clear_drag_edge();
    }

    pub fn is_dragging(&self) -> bool {
        self.dragging
    }

    pub fn includes_row(&self, row: usize) -> bool {
        !self.is_native_pointer()
            && self.cell_range.is_none()
            && self.word.is_none()
            && (self.anchor_row.min(self.current_row)..=self.anchor_row.max(self.current_row))
                .contains(&row)
    }

    pub fn selected_text(&self) -> String {
        if self.whole_buffer { return self.captured_text.clone().unwrap_or_default(); }
        if let Some(word)=&self.word {return word.text.clone();}
        if let Some(cell) = &self.cell_range {
            return cell.extract_text();
        }
        if self.is_native_pointer(){return String::new();}
        let from = self.anchor_row.min(self.current_row);
        let to = self.anchor_row.max(self.current_row);
        self.rows[from..=to]
            .iter()
            .map(|row| row.trim_end_matches(' '))
            .collect::<Vec<_>>()
            .join("\n")
    }
}

#[derive(Debug, Clone)]
struct AlacrittyRowSnapshot {
    text: String,
    cells: Vec<(u16, u16, std::ops::Range<usize>)>,
}

#[derive(Debug, Clone)]
struct AlacrittyCellRange {
    anchor_row: usize,
    anchor_col: u16,
    current_row: usize,
    current_col: u16,
    columns: u16,
    rectangle: bool,
    dragged: bool,
    rows: Vec<AlacrittyRowSnapshot>,
    wraps: Vec<bool>,
}

impl AlacrittyCellRange {
    fn ordered(&self) -> ((usize, u16), (usize, u16)) {
        let a = (self.anchor_row, self.anchor_col);
        let b = (self.current_row, self.current_col);
        if a <= b { (a, b) } else { (b, a) }
    }

    fn columns_at(&self, row: usize) -> Option<std::ops::Range<u16>> {
        if self.columns == 0 {
            return None;
        }
        let (a, b) = self.ordered();
        if !(a.0..=b.0).contains(&row) {
            return None;
        }
        let (start, end) = if self.rectangle {
            (self.anchor_col.min(self.current_col), self.anchor_col.max(self.current_col))
        } else {
            (
                if row == a.0 { a.1 } else { 0 },
                if row == b.0 { b.1 } else { self.columns - 1 },
            )
        };
        Some(start..end.saturating_add(1).min(self.columns))
    }

    fn extract_text(&self) -> String {
        if self.rows.is_empty() || self.columns == 0 {
            return String::new();
        }
        let (a, b) = self.ordered();
        let mut out = String::new();
        for row in a.0..=b.0 {
            let Some(snapshot) = self.rows.get(row) else {
                continue;
            };
            let Some(col_range) = self.columns_at(row) else {
                continue;
            };
            let mut line = String::new();
            for (col, width, range) in &snapshot.cells {
                let cell_end = col.saturating_add(*width);
                if cell_end > col_range.start && *col < col_range.end {
                    if let Some(part) = snapshot.text.get(range.clone()) {
                        line.push_str(part);
                    }
                }
            }
            let wraps_next = !self.rectangle
                && row < b.0
                && self.wraps.get(row).copied().unwrap_or(false);
            if !wraps_next {
                let trimmed_len = line.trim_end_matches(' ').len();
                line.truncate(trimmed_len);
            }
            out.push_str(&line);
            if row < b.0 && !wraps_next {
                out.push('\n');
            }
        }
        out
    }
}

#[cfg(feature = "ghostty-vt-experiment")]
#[derive(Debug,Clone)]
struct NativePointerRange {
    anchor:(u32,u16),
    current:(u32,u16),
    top:u32,
    columns:u16,
    rectangle:bool,
    dragged:bool,
    edge_scroll:Option<(i32,u16)>,
}
#[cfg(feature = "ghostty-vt-experiment")]
impl NativePointerRange {
    fn columns_at(&self,row:usize)->Option<std::ops::Range<u16>> {
        let y=self.top.checked_add(u32::try_from(row).ok()?)?;
        let (a,b)=if self.anchor<=self.current{(self.anchor,self.current)}else{(self.current,self.anchor)};
        if !(a.0..=b.0).contains(&y){return None;}
        let (start,end)=if self.rectangle {
            (a.1.min(b.1),a.1.max(b.1))
        }else{
            (if y==a.0{a.1}else{0},if y==b.0{b.1}else{self.columns-1})
        };
        Some(start..end+1)
    }
}

#[cfg(test)]
mod select_all_tests {
    use super::*;

    #[test]
    fn select_all_covers_the_history_and_survives_scrolling_but_not_new_output() {
        let target = TerminalTabContextTarget {
            handle: "one".into(), workspace_id: "w".into(), tab_id: "t".into(),
            generation: 1, workspace_generation: 1,
        };
        let mut screen = VtScreen::new(3, 20);
        screen.feed("one\r\ntwo\r\n\r\nfour\r\nfive");
        let selection = TerminalLineSelection::select_all(target.clone(), Some(1), &screen).unwrap();
        assert!((0..3).all(|row| selection.includes_row(row)) && !selection.is_dragging());
        assert_eq!(selection.copyable_text(&target, Some(1), &screen).as_deref(), Some("one\ntwo\n\nfour\nfive"));
        screen.scroll_history_page(true);
        assert!(selection.is_current_on_screen(&target, Some(1), &screen));
        assert!(!selection.is_current_on_screen(&target, Some(2), &screen));
        let empty = VtScreen::new(3, 20);
        assert!(TerminalLineSelection::select_all(target, None, &empty).is_none());
    }

    #[test]
    fn wrapped_rows_are_copied_as_one_line() {
        let target = TerminalTabContextTarget {
            handle: "one".into(), workspace_id: "w".into(), tab_id: "t".into(),
            generation: 1, workspace_generation: 1,
        };
        let mut screen = VtScreen::new(4, 5);
        screen.feed("abcdefgh\r\nend");
        let selection = TerminalLineSelection::select_all(target, None, &screen).unwrap();
        assert_eq!(selection.selected_text(), "abcdefgh\nend");
    }
}
