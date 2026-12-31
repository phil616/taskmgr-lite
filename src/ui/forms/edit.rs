use super::*;

impl UnitForm {
    pub(super) fn finish(&self, cx: &App) -> Result<Unit> {
        let mut unit = self.original.clone().unwrap_or_else(|| Unit::new("", self.kind));
        unit.title = read(&self.title, cx);
        unit.description = self.description.read(cx).value().to_string();
        unit.status = self.status;
        unit.priority = self.priority;
        unit.project_id = self.project;
        unit.color = color(&self.color, cx)?;
        let tags = read(&self.tags, cx);
        if join(&unit.tags) != tags {
            let mut unique = HashSet::new();
            unit.tags = split_list(&tags).filter(|s| unique.insert(*s)).map(str::to_owned).collect();
        }
        if self.kind.is_count() {
            unit.current_value = Some(amount(&self.current, "当前值", cx)?);
            unit.step = amount(&self.step, "步长", cx)?;
            unit.unit_label = read(&self.unit_label, cx);
            unit.remind_on_values = split_list(&read(&self.values, cx))
                .map(|s| Decimal::from_str_exact(s).with_context(|| format!("提醒阈值「{s}」无效")))
                .collect::<Result<_>>()?;
            if self.kind == Kind::CountDown {
                unit.target_value = if read(&self.target, cx).is_empty() {
                    None
                } else {
                    Some(amount(&self.target, "目标值", cx)?)
                };
                unit.allow_exceed = self.allow_exceed;
            }
        } else {
            let date = read(&self.date, cx);
            let t = match unit.reference_time() {
                _ if date.is_empty() => None,
                Some(t) if time::precise(t) == date => Some(t),
                _ => Some(time::parse(&date)?),
            };
            unit.display_unit = self.display;
            if self.kind == Kind::TimeDown {
                unit.target_time = t;
                unit.remind_before_days = numbers(&self.before, cx)?;
            } else {
                unit.start_time = t;
                unit.remind_after_days = numbers(&self.after, cx)?;
            }
        }
        unit.validate()?;
        Ok(unit)
    }
}

impl ProjectForm {
    pub(super) fn finish(&self, cx: &App) -> Result<Project> {
        let mut project = self.original.clone().unwrap_or_else(|| Project::new(""));
        project.title = read(&self.title, cx);
        project.description = self.description.read(cx).value().to_string();
        project.status = self.status;
        project.sort_order = read(&self.order, cx).parse().context("排序值必须为整数")?;
        project.color = color(&self.color, cx)?;
        project.icon = read(&self.icon, cx);
        project.validate()?;
        Ok(project)
    }
}

fn choices<T: Copy>(items: &[T], name: fn(T) -> &'static str) -> Vec<(T, String)> {
    items.iter().map(|&v| (v, name(v).to_string())).collect()
}

fn grid(n: u16) -> Div {
    div().grid().grid_cols(n).gap_3()
}

pub(super) fn hint(text: impl Into<SharedString>) -> Div {
    div().text_size(dim(13.)).text_color(rgb(SUB)).child(text.into())
}

pub(super) fn date_controls(
    id: &'static str,
    date: &Field,
    picker: &Entity<DatePickerState>,
    down: bool,
    cx: &Cx,
) -> Div {
    let input = date.clone();
    let calendar = picker.clone();
    row()
        .flex_wrap()
        .gap_2()
        .child(div().flex_1().min_w(dim(188.)).child(Input::new(date).id(id).aria_label("北京时间")))
        .child(div().w(dim(136.)).child(DatePicker::new(picker).placeholder("打开日历")))
        .child(btn("quick-date", if down { "7 天后" } else { "现在" }).on_click(cx.listener(
            move |_, _, window, cx| {
                let t = Utc::now() + TimeDelta::days(if down { 7 } else { 0 });
                let formatted = time::precise(t);
                if let Ok(civil) = formatted.parse::<jiff::civil::DateTime>() {
                    calendar.update(cx, |s, cx| s.set_date_time(civil, window, cx));
                }
                input.update(cx, |s, cx| s.set_value(formatted, window, cx));
            },
        )))
}

impl Workspace {
    pub(super) fn unit_form(&self, f: &UnitForm, cx: &Cx) -> Div {
        let narrow = self.width < 430.;
        let mut projects = vec![(None, "未分配".to_owned())];
        projects.extend(self.data.projects.iter().map(|p| (Some(p.id), p.title.chars().take(24).collect())));
        let name =
            f.project.and_then(|id| self.data.project(id)).map(|p| p.title.as_str()).unwrap_or("未分配");
        let mut form = col().gap_4();
        if f.original.is_none() {
            form = form.child(grid(if narrow { 2 } else { 4 }).gap_2().children(Kind::ALL.iter().map(
                |&kind| {
                    btn(kind.key(), kind.label())
                        .icon(kind_icon(kind))
                        .when(f.kind == kind, |s| s.primary())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(Dialog::Unit(f)) = &mut this.dialog {
                                f.kind = kind;
                                cx.notify();
                            }
                        }))
                },
            )));
        }
        form = form.child(input("unit-title", "单元标题", &f.title)).child(
            grid(if narrow { 2 } else { 3 })
                .child(named(
                    "所属项目",
                    dropdown(
                        "form-project",
                        name.chars().take(if narrow { 6 } else { 9 }).collect::<String>(),
                        f.project,
                        projects,
                        |v, k, _| {
                            if let Some(Dialog::Unit(f)) = &mut v.dialog {
                                f.project = k;
                            }
                        },
                        cx,
                    ),
                ))
                .child(named(
                    "优先级",
                    dropdown(
                        "form-priority",
                        f.priority.label(),
                        f.priority,
                        choices(Priority::ALL, Priority::label),
                        |v, k, _| {
                            if let Some(Dialog::Unit(f)) = &mut v.dialog {
                                f.priority = k;
                            }
                        },
                        cx,
                    ),
                ))
                .child(named(
                    "状态",
                    dropdown(
                        "form-status",
                        f.status.label(),
                        f.status,
                        choices(Status::ALL, Status::label),
                        |v, k, _| {
                            if let Some(Dialog::Unit(f)) = &mut v.dialog {
                                f.status = k;
                            }
                        },
                        cx,
                    ),
                )),
        );
        if f.kind.is_count() {
            let goal = f.kind == Kind::CountDown;
            form = form
                .child(
                    grid(if narrow {
                        2
                    } else if goal {
                        4
                    } else {
                        3
                    })
                    .child(input("unit-current", "当前值", &f.current))
                    .when(goal, |v| v.child(input("unit-target", "目标值（可选）", &f.target)))
                    .child(input("unit-step", "步长", &f.step))
                    .child(input("unit-label", "单位", &f.unit_label)),
                )
                .when(goal, |v| {
                    v.child(
                        Checkbox::new("allow-exceed")
                            .checked(f.allow_exceed)
                            .label("允许超出目标值")
                            .on_click(cx.listener(|this, &value, _, cx| {
                                if let Some(Dialog::Unit(f)) = &mut this.dialog {
                                    f.allow_exceed = value;
                                    cx.notify();
                                }
                            })),
                    )
                })
                .child(input("unit-thresholds", "达到数值时提醒 · 用逗号分隔", &f.values));
        } else {
            let down = f.kind == Kind::TimeDown;
            form = form
                .child(named(
                    if down {
                        "截止时间 · 北京时间，可留空"
                    } else {
                        "开始时间 · 北京时间，可留空"
                    },
                    date_controls("unit-date", &f.date, &f.picker, down, cx),
                ))
                .child(
                    row()
                        .gap_3()
                        .child(div().w(dim(106.)).child(named(
                            "显示单位",
                            dropdown(
                                "form-display",
                                f.display.label(),
                                f.display,
                                choices(DisplayUnit::ALL, DisplayUnit::label),
                                |v, k, _| {
                                    if let Some(Dialog::Unit(f)) = &mut v.dialog {
                                        f.display = k;
                                    }
                                },
                                cx,
                            ),
                        )))
                        .child(if down {
                            input("unit-before", "提前提醒天数 · 用逗号分隔", &f.before)
                        } else {
                            input("unit-after", "已过天数提醒 · 用逗号分隔", &f.after)
                        }),
                );
        }
        form.child(
            row().gap_3().child(input("unit-tags", "标签", &f.tags)).child(div().w(dim(132.)).child(input(
                "unit-color",
                "颜色",
                &f.color,
            ))),
        )
        .child(description(&f.description))
    }

    pub(super) fn project_form(&self, f: &ProjectForm, cx: &Cx) -> Div {
        col()
            .gap_4()
            .child(input("project-title", "项目名称", &f.title))
            .child(
                grid(2)
                    .child(named(
                        "项目状态",
                        dropdown(
                            "form-project-status",
                            f.status.label(),
                            f.status,
                            choices(projects::STATES, Status::label),
                            |v, k, _| {
                                if let Some(Dialog::Project(f)) = &mut v.dialog {
                                    f.status = k;
                                }
                            },
                            cx,
                        ),
                    ))
                    .child(input("project-order", "排序值 · 较小的在前", &f.order))
                    .child(input("project-color", "颜色", &f.color))
                    .child(input("project-icon", "图标", &f.icon)),
            )
            .child(
                row().gap_1().flex_wrap().children(
                    [
                        "folder",
                        "server",
                        "web",
                        "book",
                        "code",
                        "briefcase",
                        "shield",
                        "rocket",
                        "star",
                        "home",
                        "flag",
                        "heart",
                        "target",
                    ]
                    .map(|icon| {
                        tool(format!("icon-{icon}"), projects::project_icon(icon), icon).on_click(
                            cx.listener(move |this, _, window, cx| {
                                if let Some(Dialog::Project(f)) = &this.dialog {
                                    f.icon.update(cx, |s, cx| s.set_value(format!("mdi-{icon}"), window, cx));
                                }
                            }),
                        )
                    }),
                ),
            )
            .child(description(&f.description))
    }

    pub(super) fn value_form(&self, id: Id, change: Change, value: &Field, note: &Field, cx: &Cx) -> Div {
        let Some(u) = self.data.unit(id) else {
            return col().child("单元已删除");
        };
        let actions = [
            (Change::Down, "step-down", "减少一步"),
            (Change::Set(u.value()), "specify", "直接设值"),
            (Change::Up, "step-up", "增加一步"),
        ];
        col()
            .gap_4()
            .child(title(u.title.clone()))
            .child(hint(format!("当前 {}   ·   步长 {}", u.display(self.now), u.step)))
            .child(row().flex_wrap().gap_2().children(actions.map(|(next, id, text)| {
                btn(id, text)
                    .when(std::mem::discriminant(&change) == std::mem::discriminant(&next), |v| v.primary())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(Dialog::Value { change, .. }) = &mut this.dialog {
                            *change = next;
                            cx.notify();
                        }
                    }))
            })))
            .when(matches!(change, Change::Set(_)), |v| v.child(input("change-value", "新数值", value)))
            .child(input("change-note", "备注", note))
    }
}
