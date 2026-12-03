# Wireless Chargers

The **Wireless Charger** charges the energy items of every player in its range: armour, inventory and off hand, up to 10,000 µI a tick, one item per slot. It holds 200,000 µI and takes energy from any side.

- Wireless Charger: range 16 blocks.
- Wireless Charger Antenna: range 24; energy only from below.
- Advanced Antenna: range 64; energy only from below. An **Antenna Extension** on its top or a side stretches the range by 128 on that side. An extension needs an advanced antenna beside it and drops when the antenna goes.
- Right-click a charger or extension with an empty hand to show or hide its range.
- Wireless lights in range draw their energy from it. Its energy stays on the item when broken.
- The **Wireless Energy Transmitter Dish** is a crafting part.

<GameScene zoom="3" interactive={true}>
  <ImportStructure src="enderio:scenes/systems_wireless_charger.snbt" />
</GameScene>

<RecipeFor id="enderio:wireless_charger" />
<RecipeFor id="enderio:wireless_charger_antenna" />
<RecipeFor id="enderio:wireless_charger_antenna_advanced" />
<RecipeFor id="enderio:wireless_charger_antenna_extension" />
<RecipeFor id="enderio:wireless_dish" />
