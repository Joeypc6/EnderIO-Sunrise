# Dimensional Transceiver

The **Dimensional Transceiver** sends energy, items and fluids to other transceivers at any distance, even in another dimension.

On a channel tab (energy, items or fluids) type a name and press **+** to make a channel; with the lock closed it is private: only you see and use it. Select a channel and press an arrow to add it to **Send** or **Receive**, or to take it off again; **−** deletes it.

Items in the left slots are sent and arrive in the right slots of the receivers, which push them out of their sides. Fluid piped in goes on to the tanks beside a receiver. Energy above the transceiver's own share of its buffer is sent, with 10% lost on the way; fluid costs 100 µI a bucket. It also uses energy each tick, and a better capacitor gives more of the buffer to sending.

<GameScene zoom="3" interactive={true}>
  <ImportStructure src="enderio:scenes/systems_transceiver.snbt" />
</GameScene>

<RecipeFor id="enderio:dimensional_transceiver" />
