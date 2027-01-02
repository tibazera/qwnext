//! The settings page: the rows that fit what is open, kept as elements of the page and changed one by one.
use super::{
    Screens, Settings, Value,
    rows::{Maker, Opt},
};

#[derive(Default)]
pub(super) struct Options {
    pub(super) rows: Vec<Opt>,
    /// The command and the label of the row the arrow keys are on.
    selected: String,
    /// The bar the button went down on: it follows the mouse until the button is up.
    held: String,
    /// Words too long for their column are looked for before the next drawing.
    fresh: bool,
}
fn id(row: &Opt) -> String {
    format!("{}{}", row.cmd, row.label)
}
impl Options {
    /// The line of a control that was pressed; `None`: the mouse only went over it.
    pub(super) fn pressed(
        &mut self,
        kind: &str,
        args: &[String],
    ) -> Result<Option<String>, &'static str> {
        let [_, row, n] = args else {
            return Err("unknown option");
        };
        let row = row.parse().ok().and_then(|i: usize| self.rows.get(i));
        let row = row.ok_or("unknown option")?;
        match kind {
            "mousedown" => self.held = id(row),
            "mouseover" if self.held != id(row) => return Ok(None),
            _ => {}
        }
        Ok(Some(row.line(n).ok_or("unknown option")?.to_owned()))
    }
}
impl Screens {
    pub fn configs(
        &mut self,
        files: &[(String, String)],
        loaded: &str,
    ) -> Result<(), &'static str> {
        let target = self.text("cfg_name");
        let mut rows = vec![];
        for (name, when) in files {
            if !Settings::cfg_name(name) {
                return Err("invalid config name");
            }
            rows.push(row!("name"=>name.clone(),"when"=>when.clone(),"on"=>name==loaded,"asked"=>name==&self.doomed));
        }
        if !self.text("cfg_naming").is_empty()
            && files.iter().any(|(name, _)| name == &target)
            && let Some(Value::List(old)) = self.ui.get("menu", "configs")
            && !old
                .iter()
                .any(|r| matches!(r,Value::Map(m) if m.contains(&("name",target.clone().into()))))
        {
            self.name_config("")
        }
        self.ui.set("menu", "configs", rows);
        self.ui.set("menu", "cfg_now", loaded);
        Ok(())
    }
    /// The arrow keys: to the next row (1) or to the one before it (-1).
    pub fn move_option(&mut self, by: isize) {
        let Some(last) = self.options.rows.len().checked_sub(1) else {
            return;
        };
        let at = self.options.rows.iter().position(|o| o.sel);
        let at = match at {
            Some(at) => at.saturating_add_signed(by).min(last),
            None => (by.max(1) as usize - 1).min(last),
        };
        self.options.selected = id(&self.options.rows[at]);
        if let Some(&(page, _)) = self.pages.first() {
            for i in 0..=last {
                self.options.rows[i].sel = i == at;
                let row = format!("#opt-{i} .cfg-row");
                self.ui.class(page, &row, "sel", i == at);
            }
            self.ui.reveal(page, &format!("#opt-{at}"));
        }
    }
    /// The console line of left (-1) and right (1) on the row of [`Self::move_option`].
    pub fn option_line(&self, dir: isize) -> Option<&str> {
        let row = self.options.rows.iter().find(|o| o.sel)?;
        Some(row.turn(dir)).filter(|line| !line.is_empty())
    }
    /// The left button came up: no bar follows the mouse any more.
    pub fn release(&mut self) {
        self.ui.button(false);
        self.options.held.clear();
    }
    /// Shows the rows of the section that is open, or those that the search finds, with the values of `settings`. Only what
    /// changed is made again, but the rows are worked out each time: ten times a second is often enough.
    pub fn options(&mut self, settings: &Settings) -> Result<(), &'static str> {
        let Some(&(page, _)) = self.pages.first() else {
            return Err("no menu");
        };
        let tab = self.text("stab");
        let query = self.text("cfg_query");
        let words = |text: &str| self.translated(text);
        let mut now = Maker::new(settings, &self.kit, &words).page(&tab, &query);
        for row in &mut now {
            row.sel = !self.options.selected.is_empty() && id(row) == self.options.selected;
        }
        let wired = |i: usize, row: &Opt| {
            row.rml(&|kind, n| {
                let call = format!("=\"action('option', {i}, '{n}')\"");
                if kind == "click" {
                    format!(" n=\"{n}\" data-event-click{call}")
                } else {
                    format!(" n=\"{n}\" data-event-mousedown{call} data-event-mouseover{call}")
                }
            })
        };
        if now.len() != self.options.rows.len() {
            let all = now.iter().enumerate();
            let all = all.map(|(i, row)| {
                format!(
                    "<div id=\"opt-{i}\" class=\"cfg-item\">{}</div>",
                    wired(i, row)
                )
            });
            let all: String = all.collect();
            if !self.ui.set_inner(page, "#cfg-rows", &all) {
                return Err("missing settings rows");
            }
            self.options.fresh = true;
        } else {
            for (i, (row, old)) in now.iter().zip(&self.options.rows).enumerate() {
                if row != old {
                    self.ui
                        .set_inner(page, &format!("#opt-{i}"), &wired(i, row));
                    self.options.fresh = true;
                }
            }
        }
        self.ui.set("menu", "no_opts", now.is_empty());
        self.options.rows = now;
        Ok(())
    }
    /// The words of every row stand in the same columns: one too long for its own takes two.
    pub(super) fn fit_options(&mut self) {
        if std::mem::take(&mut self.options.fresh)
            && let Some(&(page, _)) = self.pages.first()
        {
            self.ui.fit(page, "#cfg-rows", 168.);
        }
    }
}
