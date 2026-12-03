# Энергия

Генераторы вырабатывают энергию (µI, как RF). **Генератор Стирлинга** сжигает топливо для печи, 60 µI/т; **Генератор сгорания** сжигает жидкое топливо (самогон, огненная вода, ракетное топливо) и нуждается в охладителе (вода или пар лёгкости). [Зомби-генераторы](zombie_generators.md) сжигают дистилляты. [Фотоэлементы](solar.md) вырабатывают энергию от солнца.

Энергетические проводники несут её к **банкам конденсаторов** и машинам:

<GameScene zoom="3" interactive={true}>
  <ImportStructure src="enderio:scenes/systems_power.snbt" />
</GameScene>

<RecipeFor id="enderio:stirling_generator" />
<RecipeFor id="enderio:simple_stirling_generator" />
<RecipeFor id="enderio:combustion_generator" />
<RecipeFor id="enderio:enhanced_combustion_generator" />
