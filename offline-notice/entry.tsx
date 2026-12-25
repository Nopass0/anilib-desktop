import { createRoot, type Root } from "react-dom/client";
import { UpdateNoticeView } from "../src/components/UpdateNoticeView";
import manifest from "../updater-core/tests/fixtures/notice-display.json";
import "../src/styles/tokens.css";
import "../src/styles/app.css";

type Mode = "default" | "available" | "withdrawn" | "unknown";

export function viewMode(hash: string): Mode {
  const match = /^#\/settings(?:\?fixture=(available|withdrawn|unknown))?(?![\s\S])/.exec(hash);
  if (!match) return "unknown";
  const selected = match[1];
  return selected === "available" || selected === "withdrawn" || selected === "unknown"
    ? selected : "default";
}

export function OfflineNotice({ mode }: { mode: Mode }) {
  const notice = mode === "available" ? manifest.available : undefined;
  return (
    <main className="page" data-ani-offline-mode={mode}>
      <h1>Настройки</h1>
      <p>Проверка отображения. Установка и сетевые запросы отключены.</p>
      <UpdateNoticeView notice={notice} />
    </main>
  );
}

export function mount(root: Root, host: Window) {
  const render = () => root.render(<OfflineNotice mode={viewMode(host.location.hash)} />);
  host.addEventListener("hashchange", render);
  render();
  return () => host.removeEventListener("hashchange", render);
}

const target = typeof document === "undefined" ? null : document.getElementById("ani-offline-notice");
if (target) mount(createRoot(target), window);
