import { setup as setupWorlds } from "./local/worlds";
import { setup as setupGallery } from "./local/gallery";

export function setupWorldsAndGallery(): void {
    setupWorlds();
    setupGallery();
}
