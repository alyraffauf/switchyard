import { useEffect, useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import { BrowserIcon } from "./icons";

interface Browser {
  id: string;
  name: string;
}

const HOST = "io.github.alyraffauf.switchyard";
const ROUTABLE = /^(https?|ftp|file):/;
const CACHE_KEY = "browsers_v2";

function getCachedBrowsers(): Browser[] {
  try {
    const raw = localStorage.getItem(CACHE_KEY);
    if (!raw) return [];
    const data = JSON.parse(raw);
    return Array.isArray(data) ? data : [];
  } catch {
    return [];
  }
}

function cacheLocal(browsers: Browser[]) {
  try {
    localStorage.setItem(CACHE_KEY, JSON.stringify(browsers));
  } catch {}
}

function launch(url: string, tabId: number, browser?: string) {
  const params = new URLSearchParams({ url });
  if (browser) params.set("browser", browser);
  chrome.tabs.update(tabId, { url: `switchyard://open?${params}` });
  window.close();
}

function App() {
  const [tab, setTab] = useState<chrome.tabs.Tab | null>(null);
  const [browsers, setBrowsers] = useState<Browser[]>(getCachedBrowsers);
  const [integrationStatus, setIntegrationStatus] = useState<
    "loading" | "connected" | "unavailable" | "macSetup"
  >("loading");

  const fetching = useRef(false);

  useEffect(() => {
    chrome.tabs.query({ active: true, currentWindow: true }, ([t]) =>
      setTab(t ?? null),
    );
  }, []);

  useEffect(() => {
    if (!tab?.url || !ROUTABLE.test(tab.url) || fetching.current) return;
    fetching.current = true;

    chrome.runtime.sendNativeMessage(
      HOST,
      { action: "listBrowsers" },
      (resp) => {
        fetching.current = false;
        const list = (resp as { browsers?: Browser[] } | undefined)?.browsers;
        const disconnected = Boolean(chrome.runtime.lastError);
        if (disconnected || !Array.isArray(list)) {
          chrome.runtime.getPlatformInfo(({ os }) => {
            if (os === "mac" && disconnected) {
              // Turning sharing off removes the Mac host registration.
              cacheLocal([]);
              setBrowsers([]);
            }
            setIntegrationStatus(os === "mac" ? "macSetup" : "unavailable");
          });
          return;
        }
        cacheLocal(list);
        setBrowsers(list);
        setIntegrationStatus("connected");
      },
    );
  }, [tab]);

  if (!tab?.url) return <div className="hint">No active tab</div>;
  if (!ROUTABLE.test(tab.url))
    return (
      <div className="hint">This page can't be opened in another browser</div>
    );

  const { url } = tab;
  const tabId = tab.id!;

  return (
    <>
      <button className="row primary" onClick={() => launch(url, tabId)}>
        <img
          src="icons/switchyard.svg"
          width="16"
          height="16"
          style={{ flexShrink: 0, marginRight: 8 }}
          alt=""
        />
        Switchyard
      </button>
      {(integrationStatus !== "loading" || browsers.length > 0) && (
        <div className="separator" />
      )}
      {integrationStatus === "connected" && browsers.length === 0 && (
        <div className="hint">No visible browsers</div>
      )}
      {integrationStatus === "macSetup" && browsers.length === 0 && (
        <div className="hint">
          Turn on browser list sharing in{" "}
          <a href="switchyard://settings/advanced">Switchyard Settings</a> under
          Advanced.
        </div>
      )}
      {integrationStatus === "unavailable" && browsers.length === 0 && (
        <div className="hint">
          <a
            href="https://switchyard.aly.codes/docs/webextension/#desktop-integration"
            target="_blank"
            rel="noreferrer"
          >
            Set up desktop integration
          </a>{" "}
          to list browsers
        </div>
      )}
      {browsers.map((b) => (
        <button
          key={b.id}
          className="row"
          title={b.id}
          onClick={() => launch(url, tabId, b.id)}
        >
          <BrowserIcon browserId={b.id} />
          {b.name}
        </button>
      ))}
    </>
  );
}

createRoot(document.getElementById("root")!).render(<App />);
