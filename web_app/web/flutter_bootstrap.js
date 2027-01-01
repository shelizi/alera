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
  const fail = () => {
    failed = true;
    notice();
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
      fail();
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
