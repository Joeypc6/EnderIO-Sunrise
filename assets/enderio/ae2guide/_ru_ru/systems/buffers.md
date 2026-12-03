# Буферы

Буферы хранят содержимое и отдают его через свои стороны (каждую сторону настраивают кнопкой ввода-вывода или ключом).

- **Буфер предметов**: 9 слотов.
- **Энергобуфер**: конденсатор и накопитель энергии; максимальные вход и выход задаются в окне.
- **Омни-буфер**: и то и другое.
- **Творческий буфер**: бесконечные энергия и предметы: то, что он отдаёт, остаётся, то, что принимает, исчезает.

<GameScene zoom="3" interactive={true}>
  <ImportStructure src="enderio:scenes/systems_buffers.snbt" />
</GameScene>

<RecipeFor id="enderio:item_buffer" />
<RecipeFor id="enderio:power_buffer" />
<RecipeFor id="enderio:omni_buffer" />
