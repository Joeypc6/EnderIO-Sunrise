# バッファ

バッファは中身を貯めて、各面から送り出します（各面はIOボタンかレンチで設定）。

- **アイテムバッファ**：9スロット。
- **電力バッファ**：キャパシタとエネルギー貯蔵を持ち、最大入出力は画面で設定します。
- **オムニバッファ**：両方。
- **クリエイティブバッファ**：無限のエネルギーとアイテム。送り出した分は残り、受け取った分は消えます。

<GameScene zoom="3" interactive={true}>
  <ImportStructure src="enderio:scenes/systems_buffers.snbt" />
</GameScene>

<RecipeFor id="enderio:item_buffer" />
<RecipeFor id="enderio:power_buffer" />
<RecipeFor id="enderio:omni_buffer" />
