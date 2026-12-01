use kargui::{App, Ui};

pub struct Demo {
    pub count: u32,
}

impl App for Demo {
    fn view(&mut self, ui: &mut Ui) {
        ui.heading("Hello, karcode");
        ui.label("ここを編集して、Ctrl+S で保存できます。").weak();
        if ui.button("数える").clicked() {
            self.count += 1;
        }
        ui.label(format!("{} 回", self.count));
    }
}
