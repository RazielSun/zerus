import { telegram } from "./telegram";

// Keep the contributions stable so toggling one adapter preserves other open views.
export const messengers = [telegram] as const;
export type Messenger = (typeof messengers)[number];
export type MessengerId = Messenger["id"];
export const availableMessengers = () => messengers.filter(m => m.settings.visible());
