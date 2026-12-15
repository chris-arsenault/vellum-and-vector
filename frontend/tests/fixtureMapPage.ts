import { openServerSaveFixture } from "./serverSaveFixture";
declare global {
  interface Window {
    openServerSaveFixture: typeof openServerSaveFixture;
    savedFixtureView(): Promise<import("@atlas/map").SavedMapDocument>;
  }
}
window.openServerSaveFixture = openServerSaveFixture;
