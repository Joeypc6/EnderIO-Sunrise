use jei::api::*;
use mod_api::*;

#[derive(Clone, Copy)]
pub(super) enum SlotRole {
    Input,
    Output,
    Other,
}

impl From<SlotRole> for RecipeIngredientRole {
    fn from(role: SlotRole) -> Self {
        match role {
            SlotRole::Input => Self::Input,
            SlotRole::Output => Self::Output,
            SlotRole::Other => Self::RenderOnly,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum AnimStart {
    Left,
    Bottom,
}

struct Items {
    at: [f32; 2],
    role: SlotRole,
    stacks: Vec<(String, u32)>,
    chance: Option<f32>,
}

struct Well {
    rect: [f32; 4],
    role: SlotRole,
    fluid: String,
    amount: u32,
    capacity: u32,
}

struct Sprite {
    name: String,
    uv: [f32; 4],
    at: [f32; 2],
}

impl Sprite {
    fn draw(&self, draw: &mut dyn DrawContext, origin: [f32; 2]) {
        let [x, y] = offset(origin, self.at);
        draw.sprite(&self.name, self.uv, [x, y, self.uv[2], self.uv[3]], None);
    }
}

struct Label {
    at: [f32; 2],
    text: Text,
    color: u32,
    centered: bool,
}

#[derive(Default)]
pub(super) struct RecipeDef {
    pub(super) id: String,
    items: Vec<Items>,
    wells: Vec<Well>,
    labels: Vec<Label>,
    background: Option<Sprite>,
    sprites: Vec<Sprite>,
    animated: Vec<(Sprite, u32, AnimStart)>,
    hovers: Vec<([f32; 4], Vec<Text>)>,
    icons: Vec<(String, [f32; 2])>,
}

impl RecipeDef {
    pub(super) fn new(id: &str) -> Self {
        Self {
            id: id.to_owned(),
            ..Self::default()
        }
    }

    fn items(mut self, x: f32, y: f32, role: SlotRole, items: &[(&str, u32)]) -> Self {
        let stacks = items
            .iter()
            .map(|(id, count)| (id.to_string(), *count))
            .collect();
        self.items.push(Items {
            at: [x, y],
            role,
            stacks,
            chance: None,
        });
        self
    }

    pub(super) fn input(self, x: f32, y: f32, items: &[(&str, u32)]) -> Self {
        self.items(x, y, SlotRole::Input, items)
    }

    pub(super) fn output(self, x: f32, y: f32, items: &[(&str, u32)]) -> Self {
        self.items(x, y, SlotRole::Output, items)
    }

    pub(super) fn other(self, x: f32, y: f32, items: &[(&str, u32)]) -> Self {
        self.items(x, y, SlotRole::Other, items)
    }

    pub(super) fn chance(mut self, chance: f32) -> Self {
        if let Some(slot) = self.items.last_mut() {
            slot.chance = Some(chance);
        }
        self
    }

    pub(super) fn fluid(
        mut self,
        rect: [f32; 4],
        role: SlotRole,
        fluid: &str,
        amount: u32,
        capacity: u32,
    ) -> Self {
        self.wells.push(Well {
            rect,
            role,
            fluid: fluid.to_owned(),
            amount,
            capacity: capacity.max(1),
        });
        self
    }

    pub(super) fn text(self, x: f32, y: f32, text: &str) -> Self {
        self.label(x, y, component(text), 0xff404040, false)
    }

    pub(super) fn text_tr(self, x: f32, y: f32, key: &str, args: &[&str]) -> Self {
        self.label(
            x,
            y,
            Text::translate_with_fallback(
                key,
                key,
                args.iter().map(|arg| component(arg)).collect(),
            ),
            0xff404040,
            false,
        )
    }

    pub(super) fn text_centered(self, x: f32, y: f32, text: &str, color: u32) -> Self {
        self.label(x, y, component(text), color, true)
    }

    fn label(mut self, x: f32, y: f32, text: Text, color: u32, centered: bool) -> Self {
        self.labels.push(Label {
            at: [x, y],
            text,
            color,
            centered,
        });
        self
    }

    pub(super) fn background(mut self, name: &str, uv: [f32; 4]) -> Self {
        self.background = Some(Sprite {
            name: name.to_owned(),
            uv,
            at: [0.0; 2],
        });
        self
    }

    pub(super) fn sprite(mut self, name: &str, uv: [f32; 4], x: f32, y: f32) -> Self {
        self.sprites.push(Sprite {
            name: name.to_owned(),
            uv,
            at: [x, y],
        });
        self
    }

    pub(super) fn animated_dir(
        mut self,
        name: &str,
        uv: [f32; 4],
        x: f32,
        y: f32,
        period: u32,
        start: AnimStart,
    ) -> Self {
        self.animated.push((
            Sprite {
                name: name.to_owned(),
                uv,
                at: [x, y],
            },
            period.max(1),
            start,
        ));
        self
    }

    pub(super) fn hover(mut self, rect: [f32; 4], lines: &[&str]) -> Self {
        self.hovers.push((
            rect,
            lines
                .iter()
                .map(|line| Text::translate(*line, Vec::new()))
                .collect(),
        ));
        self
    }

    pub(super) fn icon(mut self, id: &str, x: f32, y: f32) -> Self {
        self.icons.push((id.to_owned(), [x, y]));
        self
    }

    pub(super) fn prepare(self, host: &dyn ClientHost) -> Card {
        let mut slots = Vec::new();
        for items in &self.items {
            let [x, y] = items.at;
            let mut slot = RecipeSlot::new(items.role.into(), x as i32 - 1, y as i32 - 1);
            slot.add_item_stacks(
                items
                    .stacks
                    .iter()
                    .filter_map(|(id, count)| stack(host, id, *count)),
            );
            slots.push(slot);
        }
        for well in &self.wells {
            let Some(key) = host.fluid_key(&well.fluid) else {
                continue;
            };
            let [x, y, _, height] = well.rect;
            // Built-in JEI uses an 18 px hit box. Anchor it at the bottom of the tank.
            let mut slot = RecipeSlot::new(
                well.role.into(),
                x as i32 - 1,
                (y + height - 16.0) as i32 - 1,
            );
            slot.add_fluid_stack(FluidStack::new(key, well.amount));
            slots.push(slot);
        }
        let icons = self
            .icons
            .iter()
            .filter_map(|(id, at)| Some((stack(host, id, 1)?.item(), *at)))
            .collect();
        let labels = self
            .labels
            .iter()
            .map(|label| {
                (
                    label.at,
                    host.text_string(&label.text),
                    label.color,
                    label.centered,
                )
            })
            .collect();
        Card {
            def: self,
            slots,
            labels,
            icons,
        }
    }
}

pub(super) fn stack(host: &dyn Host, id: &str, count: u32) -> Option<ItemStack> {
    ItemStack::new(host.item_key(&Identifier::parse(id).ok()?)?, count)
}

pub(super) fn tr_arg(key: &str) -> String {
    format!("\u{1}{key}")
}

fn component(text: &str) -> Text {
    if let Some(key) = text.strip_prefix('\u{1}') {
        Text::translate(key, Vec::new())
    } else {
        Text::literal(text)
    }
}

pub(super) struct Card {
    def: RecipeDef,
    slots: Vec<RecipeSlot>,
    labels: Vec<([f32; 2], String, u32, bool)>,
    icons: Vec<(ItemKey, [f32; 2])>,
}

pub(super) struct Category {
    pub id: &'static str,
    pub title: &'static str,
    pub size: [i32; 2],
}

impl RecipeCategory for Category {
    fn recipe_type(&self) -> RecipeTypeId {
        RecipeTypeId(self.id.into())
    }

    fn title(&self) -> Text {
        Text::translate(self.title, Vec::new())
    }

    fn width(&self) -> i32 {
        self.size[0]
    }
    fn height(&self) -> i32 {
        self.size[1]
    }

    fn set_recipe(
        &self,
        builder: &mut RecipeLayoutBuilder,
        recipe: &RegisteredRecipe,
        _focus: &FocusGroup,
    ) {
        if let Some(card) = recipe.downcast_ref::<Card>() {
            builder.slots.clone_from(&card.slots);
        }
    }

    fn draw(
        &self,
        recipe: &RegisteredRecipe,
        slots: &[RecipeSlot],
        draw: &mut dyn DrawContext,
        origin: [f32; 2],
        _mouse: [f32; 2],
        ticks: i32,
    ) {
        let Some(card) = recipe.downcast_ref::<Card>() else {
            return;
        };
        // This SDK draws the standard slots first. Redraw their ingredients over Ender IO's own background.
        if let Some(background) = &card.def.background {
            background.draw(draw, origin);
            for slot in slots {
                let at = offset(origin, [slot.x as f32 + 1.0, slot.y as f32 + 1.0]);
                if let Some(TypedIngredient::Item(stack)) = slot.displayed_at(ticks as usize / 20) {
                    let count = (stack.count() > 1).then(|| stack.count().to_string());
                    draw.gui_draw_item_with(stack, at, count.as_deref());
                }
            }
        }
        for (items, slot) in card.def.items.iter().zip(slots) {
            if let Some(chance) = items.chance.filter(|chance| *chance < 1.0) {
                let text = format!("{:.1}%", chance * 100.0);
                let at = offset(
                    origin,
                    [
                        slot.x as f32 + (18.0 - draw.text_width(&text)) / 2.0,
                        slot.y as f32 + 19.0,
                    ],
                );
                draw.text(&text, at, 0xff404040, false);
            }
        }
        for well in &card.def.wells {
            draw_well(draw, origin, well);
        }
        for (key, at) in &card.icons {
            draw.item(*key, offset(origin, *at), 16.0);
        }
        for (sprite, period, start) in &card.def.animated {
            let progress = ((ticks as u32).wrapping_mul(50) % period) as f32 / *period as f32;
            let mut uv = sprite.uv;
            let mut at = offset(origin, sprite.at);
            match start {
                AnimStart::Left => uv[2] = (uv[2] * progress).floor(),
                AnimStart::Bottom => {
                    let hidden = (uv[3] * (1.0 - progress)).ceil();
                    uv[1] += hidden;
                    at[1] += hidden;
                    uv[3] -= hidden;
                }
            }
            if uv[2] > 0.0 && uv[3] > 0.0 {
                draw.sprite(&sprite.name, uv, [at[0], at[1], uv[2], uv[3]], None);
            }
        }
        for sprite in &card.def.sprites {
            sprite.draw(draw, origin);
        }
        for (at, text, color, centered) in &card.labels {
            let [mut x, y] = offset(origin, *at);
            if *centered {
                x -= draw.text_width(text) / 2.0;
            }
            draw.text(text, [x, y], *color, false);
        }
    }

    fn tooltip(
        &self,
        recipe: &RegisteredRecipe,
        _slots: &[RecipeSlot],
        mouse: [f32; 2],
    ) -> Vec<Text> {
        let Some(card) = recipe.downcast_ref::<Card>() else {
            return Vec::new();
        };
        // TODO(814d486): the built-in recipe screen does not dispatch category tooltips yet.
        card.def
            .hovers
            .iter()
            .filter(|(rect, _)| crate::ui::inside(*rect, mouse))
            .flat_map(|(_, lines)| lines.iter().cloned())
            .collect()
    }
}

fn offset(origin: [f32; 2], at: [f32; 2]) -> [f32; 2] {
    [origin[0] + at[0], origin[1] + at[1]]
}

fn draw_well(draw: &mut dyn DrawContext, origin: [f32; 2], well: &Well) {
    let [x, y] = offset(origin, [well.rect[0], well.rect[1]]);
    let [_, _, w, h] = well.rect;
    draw.fill([x - 1.0, y - 1.0, w + 2.0, h + 2.0], 0xff373737);
    draw.fill([x, y, w, h], 0xff8b8b8b);
    let filled = (h * (well.amount as f32 / well.capacity as f32).min(1.0))
        .max(1.0)
        .round();
    let mut bottom = y + h;
    let top = bottom - filled;
    while bottom > top {
        let step = (bottom - top).min(16.0);
        let mut left = x;
        while left < x + w {
            let size = (x + w - left).min(step);
            let mut tile_y = bottom - size;
            loop {
                draw.fluid(&well.fluid, [left, tile_y.max(bottom - step)], size);
                if tile_y <= bottom - step {
                    break;
                }
                tile_y -= size;
            }
            left += size;
        }
        bottom -= step;
    }
}
