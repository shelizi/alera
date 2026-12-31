// Template for the generated flutter_bootstrap.js. The Flutter tool replaces
// the {{...}} placeholders when it builds or serves the app; keep them as is.
{{flutter_js}}
{{flutter_build_config}}

(function () {
  const params = new URLSearchParams(window.location.search);
  // The only renderer override accepted from the URL is the JavaScript one.
  const renderer = params.get('renderer') === 'canvaskit' ? 'canvaskit' : undefined;

  const loaded = Promise.resolve(
    _flutter.loader.load({
      serviceWorkerSettings: {
        serviceWorkerVersion: {{flutter_service_worker_version}}
      },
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
    loaded.catch((error) => console.error('Alera failed to load:', error));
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
