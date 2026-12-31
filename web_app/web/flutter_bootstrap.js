// Template for the generated flutter_bootstrap.js. The Flutter tool replaces
// the {{...}} placeholders when it builds or serves the app; keep them as is.
{{flutter_js}}
{{flutter_build_config}}

(function () {
  const params = new URLSearchParams(window.location.search);
  // The only renderer override accepted from the URL is the JavaScript one.
  const renderer = params.get('renderer') === 'canvaskit' ? 'canvaskit' : undefined;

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
  const offerReload = () => {
    if (started || document.getElementById('alera-reload')) return;
    const button = document.createElement('button');
    button.id = 'alera-reload';
    button.type = 'button';
    button.textContent = navigator.language.toLowerCase().startsWith('zh')
      ? '載入失敗，按此重新載入'
      : 'Alera did not load. Reload';
    button.style.cssText =
      'position:fixed;left:50%;bottom:24px;transform:translateX(-50%);' +
      'z-index:1;padding:12px 20px;border:1px solid #323232;' +
      'border-radius:8px;background:#242424;color:#f5f5f5;font:14px sans-serif';
    button.addEventListener('click', () => window.location.reload());
    document.body.appendChild(button);
  };
  let started = false;
  const slow = window.setTimeout(offerReload, 45000);
  window.addEventListener('flutter-first-frame', () => {
    started = true;
    window.clearTimeout(slow);
    const button = document.getElementById('alera-reload');
    if (button) button.remove();
  });

  const loaded = Promise.resolve(
    _flutter.loader.load({
      config: {
        renderer: renderer,
        // Without COOP/COEP, skwasm runs single-threaded; the loader warns
        // about that once, which is expected for this deployment.
        suppressMultithreadingWarning: true,
      },
    })
  );

  const builds = (_flutter.buildConfig && _flutter.buildConfig.builds) || [];
  if (!builds.some((build) => build.compileTarget === 'dart2wasm')) {
    // A JavaScript-only build has no other renderer to fall back to.
    loaded.catch((error) => {
      console.error('Alera failed to load:', error);
      offerReload();
    });
    return;
  }

  // The loader picks the wasm build on capable browsers but does not fall
  // back when it fails, which leaves a blank page. Retry once with the
  // JavaScript renderer forced through the URL. The renderer parameter
  // itself stops a second attempt after the reload; the sessionStorage flag
  // is a second guard for the same purpose. Storage can be unavailable, in
  // which case the parameter alone still prevents a loop.
  const RETRY_KEY = 'alera.web.loadRetry';
  let retried = false;
  try {
    retried = window.sessionStorage.getItem(RETRY_KEY) === '1';
  } catch (error) {}

  loaded.then(
    () => {
      try {
        window.sessionStorage.removeItem(RETRY_KEY);
      } catch (error) {}
    },
    (error) => {
      console.error('Alera failed to load:', error);
      if (renderer === 'canvaskit' || retried) {
        offerReload();
        return;
      }
      try {
        window.sessionStorage.setItem(RETRY_KEY, '1');
      } catch (storageError) {}
      const url = new URL(window.location.href);
      url.searchParams.set('renderer', 'canvaskit');
      window.location.replace(url.href);
    }
  );
})();
