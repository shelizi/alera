// Template for the generated flutter_bootstrap.js. The Flutter tool replaces
// the {{...}} placeholders when it builds or serves the app; keep them as is.
{{flutter_js}}
{{flutter_build_config}}

(function () {
  const params = new URLSearchParams(window.location.search);
  // The only renderer a user can ask for is the JavaScript one. The choice is
  // kept in this browser until ?renderer=auto, because an installed app has no
  // address bar to type it again. `fallback` marks the reload this script makes
  // after a failed start, which is not a choice and is not kept.
  const CHOICE_KEY = 'alera.web.renderer';
  const asked = params.get('renderer');
  const fallenBack = params.has('fallback');
  let kept = false;
  try {
    if (asked === 'auto') {
      window.localStorage.removeItem(CHOICE_KEY);
    } else if (asked === 'canvaskit' && !fallenBack) {
      window.localStorage.setItem(CHOICE_KEY, 'canvaskit');
    }
    kept = window.localStorage.getItem(CHOICE_KEY) === 'canvaskit';
  } catch (error) {}
  const renderer = asked === 'canvaskit' || kept ? 'canvaskit' : undefined;

  // No service worker keeps files of this app, so a reload always gets what the
  // server has. One that an older build registered is taken away.
  try {
    navigator.serviceWorker.getRegistrations().then((registrations) => {
      for (const registration of registrations) {
        const worker = registration.active || registration.waiting;
        if (worker && worker.scriptURL.includes('flutter_service_worker.js')) {
          registration.unregister();
        }
      }
    }, () => {});
  } catch (error) {}

  // A page that was loaded in the middle of a deployment may never start, and
  // an installed app has no reload button of its own.
  const language = navigator.language.toLowerCase();
  const words = /^zh-(tw|hk|mo|hant)/.test(language)
    ? ['載入比較久，可以繼續等。', '載入失敗。', '重新載入']
    : language.startsWith('zh')
      ? ['加载时间较长，可以继续等待。', '加载失败。', '重新加载']
      : language.startsWith('ja')
        ? ['読み込みに時間がかかっています。このまま待てます。', '読み込めませんでした。', '再読み込み']
        : ['Loading is taking longer. You can keep waiting.', 'Alera did not load.', 'Reload'];
  // Why it did not load and what to do: no connection, sign-in ended, server
  // error, or it was reached and the app still did not start.
  const reasons = /^zh-(tw|hk|mo|hant)/.test(language)
    ? {
        offline: '連不上伺服器。請檢查網路後重新載入。',
        signedOut: '登入已過期。請重新載入並再登入一次。',
        server: '伺服器回應錯誤（{status}）。請稍後重新載入。',
        app: '伺服器連得上，但程式沒有啟動。請重新載入；仍失敗時清除快取或換一個瀏覽器。',
        details: '詳細資訊',
      }
    : language.startsWith('zh')
      ? {
          offline: '连不上服务器。请检查网络后重新加载。',
          signedOut: '登录已过期。请重新加载并再登录一次。',
          server: '服务器返回错误（{status}）。请稍后重新加载。',
          app: '服务器连得上，但程序没有启动。请重新加载；仍失败时清除缓存或换一个浏览器。',
          details: '详细信息',
        }
      : language.startsWith('ja')
        ? {
            offline: 'サーバーに接続できません。ネットワークを確認して再読み込みしてください。',
            signedOut: 'ログインの期限が切れました。再読み込みして、もう一度ログインしてください。',
            server: 'サーバーがエラーを返しました（{status}）。しばらくしてから再読み込みしてください。',
            app: 'サーバーには接続できますが、アプリが起動しません。再読み込みしてください。直らない場合はキャッシュを消すか、別のブラウザーをお使いください。',
            details: '詳細',
          }
        : {
            offline: 'The server cannot be reached. Check the network, then reload.',
            signedOut: 'Your sign-in has ended. Reload and sign in again.',
            server: 'The server answered with an error ({status}). Reload in a moment.',
            app: 'The server was reached but the app did not start. Reload, and if it fails again clear the cache or try another browser.',
            details: 'Details',
          };
  let started = false;
  let failed = false;

  // Only says that it failed when it did: a slow network is still loading.
  const notice = () => {
    if (started) return;
    let box = document.getElementById('alera-reload');
    if (!box) {
      box = document.createElement('div');
      box.id = 'alera-reload';
      box.style.cssText =
        'position:fixed;left:16px;right:16px;bottom:24px;z-index:1;' +
        'display:flex;flex-wrap:wrap;gap:12px;align-items:center;' +
        'justify-content:center;color:#f5f5f5;font:14px sans-serif';
      const text = document.createElement('span');
      const button = document.createElement('button');
      button.type = 'button';
      button.textContent = words[2];
      button.style.cssText =
        'min-height:44px;padding:0 20px;border:1px solid #323232;' +
        'border-radius:8px;background:#242424;color:inherit;font:inherit';
      button.addEventListener('click', () => window.location.reload());
      box.append(text, button);
      document.body.appendChild(box);
    }
    box.firstChild.textContent = words[failed ? 1 : 0];
  };
  const why = async () => {
    if (navigator.onLine === false) return reasons.offline;
    try {
      const answer = await window.fetch(`flutter_bootstrap.js?probe=${Date.now()}`, {
        cache: 'no-store',
        redirect: 'manual',
      });
      // A sign-in page in front of the server redirects or refuses.
      if (answer.type === 'opaqueredirect' || answer.status === 401 || answer.status === 403) {
        return reasons.signedOut;
      }
      return answer.ok ? reasons.app : reasons.server.replace('{status}', answer.status);
    } catch (error) {
      return reasons.offline;
    }
  };
  const explain = async (error) => {
    const reason = await why();
    const box = document.getElementById('alera-reload');
    if (!box || document.getElementById('alera-reason')) return;
    const line = document.createElement('div');
    line.id = 'alera-reason';
    line.setAttribute('role', 'alert');
    line.style.cssText = 'flex-basis:100%;text-align:center';
    line.textContent = reason;
    box.append(line);
    if (!error) return;
    const details = document.createElement('details');
    details.style.cssText = 'flex-basis:100%;text-align:center;word-break:break-word';
    const summary = document.createElement('summary');
    summary.textContent = reasons.details;
    summary.style.cssText = 'min-height:44px;line-height:44px;cursor:pointer';
    details.append(summary, String(error.message || error));
    box.append(details);
  };
  const fail = (error) => {
    failed = true;
    notice();
    explain(error);
  };

  // The loader picks the WebAssembly build on capable browsers and does not
  // fall back when that fails, which leaves a blank page. Load the page again
  // with the JavaScript renderer forced through the URL. A page that already
  // forces it never does so again, so this cannot loop. Only errors lead here,
  // never the time a load takes.
  const builds = (_flutter.buildConfig && _flutter.buildConfig.builds) || [];
  const canFallBack =
    renderer === undefined &&
    builds.some((build) => build.compileTarget === 'dart2wasm');
  let leaving = false;
  const broke = (error) => {
    if (started || leaving) return;
    console.error('Alera failed to load:', error);
    if (!canFallBack) {
      fail(error);
      return;
    }
    leaving = true;
    const url = new URL(window.location.href);
    url.searchParams.set('renderer', 'canvaskit');
    url.searchParams.set('fallback', '1');
    window.location.replace(url.href);
  };

  // The renderer swallows a .wasm file it cannot download or link and then
  // waits for it forever, so the failure is only visible here.
  const webAssembly = window.WebAssembly || {};
  const originals = {};
  for (const name of ['compile', 'compileStreaming', 'instantiate', 'instantiateStreaming']) {
    const original = webAssembly[name];
    if (!original) continue;
    originals[name] = original;
    webAssembly[name] = (...args) =>
      original.apply(webAssembly, args).catch((error) => {
        broke(error);
        throw error;
      });
  }
  // A trap of the WebAssembly code on the way to the first frame is the end of
  // it. An uncaught Dart error may not be, so that one only counts when no
  // frame follows. Files of two deployments mixed together end up there.
  const isA = (error, name) => Boolean(webAssembly[name]) && error instanceof webAssembly[name];
  let doubt;
  const judge = (error) => {
    if (['CompileError', 'LinkError', 'RuntimeError'].some((name) => isA(error, name))) {
      broke(error);
    } else if (canFallBack && isA(error, 'Exception') && !doubt) {
      doubt = window.setTimeout(() => broke(error), 10000);
    }
  };
  const onError = (event) => {
    // A script that cannot be loaded never ends the loader's wait either.
    const script = event.target;
    if (script instanceof HTMLScriptElement) {
      broke(new Error(`Cannot load ${script.src}`));
    } else {
      judge(event.error);
    }
  };
  const onRejection = (event) => judge(event.reason);
  // Capturing, because the error of a script element does not bubble.
  window.addEventListener('error', onError, true);
  window.addEventListener('unhandledrejection', onRejection);

  const slow = window.setTimeout(notice, 45000);
  window.addEventListener('flutter-first-frame', () => {
    started = true;
    window.clearTimeout(slow);
    window.clearTimeout(doubt);
    window.removeEventListener('error', onError, true);
    window.removeEventListener('unhandledrejection', onRejection);
    Object.assign(webAssembly, originals);
    const box = document.getElementById('alera-reload');
    if (box) box.remove();
    // So that the next reload tries the WebAssembly build again.
    if (fallenBack) {
      const url = new URL(window.location.href);
      url.searchParams.delete('renderer');
      url.searchParams.delete('fallback');
      window.history.replaceState(window.history.state, '', url.href);
    }
  });

  const config = {
    renderer: renderer,
    // Without COOP/COEP, skwasm runs single-threaded; the loader warns
    // about that once, which is expected for this deployment.
    suppressMultithreadingWarning: true,
  };
  Promise.resolve(
    _flutter.loader.load({
      config: config,
      // The default does not wait for these two, so their errors would be lost.
      onEntrypointLoaded: async (engineInitializer) => {
        try {
          const appRunner = await engineInitializer.initializeEngine(config);
          await appRunner.runApp();
        } catch (error) {
          broke(error);
        }
      },
    })
  ).catch(broke);
})();
