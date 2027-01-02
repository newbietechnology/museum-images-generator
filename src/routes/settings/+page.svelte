<script lang="ts">
  import { onMount } from "svelte";
  import SettingsAboutTab from "$lib/components/settings/SettingsAboutTab.svelte";
  import SettingsGeneralTab from "$lib/components/settings/SettingsGeneralTab.svelte";
  import SettingsHardwareTab from "$lib/components/settings/SettingsHardwareTab.svelte";
  import SettingsHeader from "$lib/components/settings/SettingsHeader.svelte";
  import SettingsModelTab from "$lib/components/settings/SettingsModelTab.svelte";
  import SettingsRuntimeTab from "$lib/components/settings/SettingsRuntimeTab.svelte";
  import * as Tabs from "$lib/components/ui/tabs";
  import {
    clearCache,
    getHardwareInfo,
    isTauriRuntime,
    pickFilesDialog,
    pickFolderDialog,
    revealInExplorer,
  } from "$lib/ipc";
  import * as m from "$lib/paraglide/messages";
  import { modelsStore, runtimesStore, settingsStore } from "$lib/stores";
  import type {
    HardwareInfo,
    ModelFeature,
    RuntimeChannel,
    RuntimePackInfo,
  } from "$lib/types/ipc";
  import type {
    AppLocale,
    ExecutionProvider,
    FontSize,
    ModelQualityTier,
    SettingsTabId,
    ThemeMode,
  } from "$lib/types/settings";
  import { formatBytes } from "$lib/utils/files";
  import {
    getExpectedImportExtension,
    resolveSettingsTabFromHash,
  } from "$lib/utils/models";

  let activeTab = $state<SettingsTabId>("general");
  let hardwareInfo = $state<HardwareInfo | null>(null);
  let loadingHardware = $state(false);
  let hardwareError = $state<string | null>(null);
  let clearingCache = $state(false);
  let cacheFeedback = $state<string | null>(null);
  let cacheError = $state<string | null>(null);
  let changingFolder = $state(false);
  let importingModel = $state(false);
  let storageStatusMessage = $state<string | null>(null);
  let storageErrorMessage = $state<string | null>(null);

  async function loadHardwareInfo(): Promise<void> {
    if (!isTauriRuntime()) {
      return;
    }
    loadingHardware = true;
    hardwareError = null;
    try {
      hardwareInfo = await getHardwareInfo();
    } catch (err) {
      hardwareError =
        err instanceof Error ? err.message : m.errors_unknown_message();
    } finally {
      loadingHardware = false;
    }
  }

  onMount(() => {
    const syncTabFromHash = () => {
      const resolved = resolveSettingsTabFromHash(window.location.hash);
      if (resolved) {
        activeTab = resolved;
      }
    };

    syncTabFromHash();
    void loadHardwareInfo();
    if (!modelsStore.hydrated) {
      void modelsStore.refresh();
    }
    if (!runtimesStore.hydrated) {
      void runtimesStore.refresh(settingsStore.runtimeUpdateChannel);
    }

    window.addEventListener("hashchange", syncTabFromHash);
    return () => {
      window.removeEventListener("hashchange", syncTabFromHash);
    };
  });

  function handleTabChange(next: string): void {
    if (
      next === "general" ||
      next === "hardware" ||
      next === "runtime" ||
      next === "model" ||
      next === "about"
    ) {
      activeTab = next;
    }
  }

  function handleLocaleChange(locale: AppLocale): void {
    void settingsStore.setLocale(locale);
  }

  function handleThemeChange(theme: ThemeMode): void {
    void settingsStore.setTheme(theme);
  }

  function handleFontSizeChange(fontSize: FontSize): void {
    void settingsStore.setFontSize(fontSize);
  }

  function handleExecutionProviderChange(provider: ExecutionProvider): void {
    void settingsStore.setExecutionProvider(provider);
  }

  function handleModelQualityTierChange(tier: ModelQualityTier): void {
    settingsStore.setModelQualityTier(tier);
  }

  function handleResetHardwareDefaults(): void {
    const recommended = hardwareInfo?.recommendedProvider ?? "auto";
    void settingsStore.setExecutionProvider(recommended);
  }

  function handleActiveRuntimeChange(runtimeId: string): void {
    void runtimesStore.setActive("gguf", runtimeId);
  }

  function handleActiveSdRuntimeChange(runtimeId: string): void {
    void runtimesStore.setActive("stable_diffusion", runtimeId);
  }

  function handleSetActiveRuntimeCard(pack: RuntimePackInfo): void {
    void runtimesStore.setActive(pack.format, pack.id);
  }

  function handleRuntimeAutoUpdateChange(enabled: boolean): void {
    void settingsStore.setRuntimeAutoUpdate(enabled);
  }

  async function handleRuntimeChannelChange(
    channel: RuntimeChannel,
  ): Promise<void> {
    const updated = await settingsStore.setRuntimeUpdateChannel(channel);
    if (updated) {
      await runtimesStore.refresh(channel);
    }
  }

  function handleCheckRuntimeUpdates(): void {
    void runtimesStore.checkUpdates(settingsStore.runtimeUpdateChannel);
  }

  function handleInstallRuntime(runtimeId: string): void {
    void runtimesStore.install(runtimeId, settingsStore.runtimeUpdateChannel);
  }

  function handleMaxConcurrentJobsChange(count: number): void {
    void settingsStore.setMaxConcurrentJobs(count);
  }

  async function handleClearCache(): Promise<void> {
    clearingCache = true;
    cacheFeedback = null;
    cacheError = null;
    try {
      const freedBytes = await clearCache();
      cacheFeedback =
        freedBytes > 0
          ? m.settings_general_clear_cache_success({
              size: formatBytes(freedBytes),
            })
          : m.settings_general_clear_cache_empty();
    } catch (err) {
      cacheError =
        err instanceof Error ? err.message : m.errors_unknown_message();
    } finally {
      clearingCache = false;
    }
  }

  async function handleChangeFolder(): Promise<void> {
    storageStatusMessage = null;
    storageErrorMessage = null;

    const selected = await pickFolderDialog(
      settingsStore.modelStorageDir ?? undefined,
    );
    if (!selected || selected === settingsStore.modelStorageDir) {
      return;
    }

    changingFolder = true;
    try {
      const updated = await settingsStore.setModelStorageDir(selected);
      if (updated) {
        await modelsStore.refresh();
        storageStatusMessage = m.settings_model_storage_updated();
      } else {
        storageErrorMessage =
          settingsStore.error ?? m.errors_unknown_message();
      }
    } finally {
      changingFolder = false;
    }
  }

  async function handleImportModel(feature: ModelFeature): Promise<boolean> {
    storageStatusMessage = null;
    storageErrorMessage = null;

    const expectedExt = getExpectedImportExtension(feature);
    const selectedPaths = await pickFilesDialog({
      multiple: false,
      extensions: [expectedExt],
      filterName: expectedExt === "gguf" ? "GGUF Model" : "ONNX Model",
    });
    const sourcePath = selectedPaths[0];
    if (!sourcePath) {
      return false;
    }

    importingModel = true;
    try {
      const imported = await modelsStore.importLocal(feature, sourcePath);
      if (imported) {
        storageStatusMessage = m.settings_model_import_success({
          name: imported.name,
        });
        return true;
      }
      storageErrorMessage =
        modelsStore.importError ?? m.errors_unknown_message();
      return true;
    } finally {
      importingModel = false;
    }
  }

  function handleModelDownload(modelId: string): void {
    void modelsStore.download(modelId);
  }

  function handleModelPause(modelId: string): void {
    void modelsStore.pauseDownload(modelId);
  }

  function handleModelCancel(modelId: string): void {
    void modelsStore.cancelDownload(modelId);
  }

  function handleModelDelete(modelId: string): void {
    void modelsStore.remove(modelId);
  }

  async function handleModelRevealLocation(
    installedPath: string,
  ): Promise<void> {
    storageErrorMessage = null;
    try {
      await revealInExplorer(installedPath);
    } catch (err) {
      storageErrorMessage =
        err instanceof Error ? err.message : m.errors_unknown_message();
    }
  }

  function handleModelSetDefault(feature: ModelFeature, modelId: string): void {
    void modelsStore.setDefault(feature, modelId);
  }
</script>

<svelte:head>
  <title>{m.settings_page_title()}</title>
</svelte:head>

<main class="min-h-screen bg-background text-foreground">
  <div class="mx-auto flex w-full max-w-5xl flex-col gap-6 px-4 py-7 sm:px-8">
    <SettingsHeader />

    <Tabs.Root
      value={activeTab}
      onValueChange={handleTabChange}
      class="flex flex-col gap-6"
    >
      <Tabs.List
        variant="line"
        class="h-auto w-full justify-start gap-1 rounded-none border-b border-border bg-transparent p-0"
      >
        <Tabs.Trigger
          value="general"
          class="flex-none rounded-none px-4 py-2.5 text-sm font-medium text-muted-foreground after:bottom-0 after:bg-primary data-active:font-semibold data-active:text-foreground"
        >
          {m.settings_tab_general()}
        </Tabs.Trigger>
        <Tabs.Trigger
          value="hardware"
          class="flex-none rounded-none px-4 py-2.5 text-sm font-medium text-muted-foreground after:bottom-0 after:bg-primary data-active:font-semibold data-active:text-foreground"
        >
          {m.settings_tab_hardware()}
        </Tabs.Trigger>
        <Tabs.Trigger
          value="runtime"
          class="flex-none rounded-none px-4 py-2.5 text-sm font-medium text-muted-foreground after:bottom-0 after:bg-primary data-active:font-semibold data-active:text-foreground"
        >
          {m.settings_tab_runtime()}
        </Tabs.Trigger>
        <Tabs.Trigger
          value="model"
          class="flex-none rounded-none px-4 py-2.5 text-sm font-medium text-muted-foreground after:bottom-0 after:bg-primary data-active:font-semibold data-active:text-foreground"
        >
          {m.settings_tab_model()}
        </Tabs.Trigger>
        <Tabs.Trigger
          value="about"
          class="flex-none rounded-none px-4 py-2.5 text-sm font-medium text-muted-foreground after:bottom-0 after:bg-primary data-active:font-semibold data-active:text-foreground"
        >
          {m.settings_tab_about()}
        </Tabs.Trigger>
      </Tabs.List>

      <Tabs.Content value="general">
        <SettingsGeneralTab
          locale={settingsStore.locale}
          theme={settingsStore.theme}
          fontSize={settingsStore.fontSize}
          onLocaleChange={handleLocaleChange}
          onThemeChange={handleThemeChange}
          onFontSizeChange={handleFontSizeChange}
        />
      </Tabs.Content>

      <Tabs.Content value="hardware">
        <SettingsHardwareTab
          {hardwareInfo}
          loading={loadingHardware}
          error={hardwareError}
          executionProvider={settingsStore.executionProvider}
          onExecutionProviderChange={handleExecutionProviderChange}
          onResetHardwareDefaults={handleResetHardwareDefaults}
        />
      </Tabs.Content>

      <Tabs.Content value="runtime">
        <SettingsRuntimeTab
          runtimes={runtimesStore.runtimes}
          activeGgufRuntimeId={settingsStore.activeRuntimes.gguf ?? null}
          activeSdRuntimeId={settingsStore.activeRuntimes.stable_diffusion ??
            null}
          runtimeAutoUpdate={settingsStore.runtimeAutoUpdate}
          runtimeUpdateChannel={settingsStore.runtimeUpdateChannel}
          checkingUpdates={runtimesStore.checkingUpdates}
          lastUpdateCheckCount={runtimesStore.lastUpdateCheckCount}
          runtimeError={runtimesStore.error}
          getProgress={runtimesStore.getProgress}
          getRuntimeError={runtimesStore.getRuntimeError}
          isBusy={runtimesStore.isBusy}
          onActiveRuntimeChange={handleActiveRuntimeChange}
          onActiveSdRuntimeChange={handleActiveSdRuntimeChange}
          onRuntimeAutoUpdateChange={handleRuntimeAutoUpdateChange}
          onRuntimeChannelChange={handleRuntimeChannelChange}
          onCheckUpdates={handleCheckRuntimeUpdates}
          onInstallRuntime={handleInstallRuntime}
          onSetActiveRuntimeCard={handleSetActiveRuntimeCard}
          maxConcurrentJobs={settingsStore.maxConcurrentJobs}
          {clearingCache}
          {cacheFeedback}
          {cacheError}
          onMaxConcurrentJobsChange={handleMaxConcurrentJobsChange}
          onClearCache={handleClearCache}
        />
      </Tabs.Content>

      <Tabs.Content value="model">
        <SettingsModelTab
          storageDir={settingsStore.modelStorageDir}
          models={modelsStore.models}
          modelQualityTier={settingsStore.modelQualityTier}
          {changingFolder}
          {importingModel}
          {storageStatusMessage}
          {storageErrorMessage}
          error={modelsStore.error}
          getProgress={modelsStore.getProgress}
          getModelError={modelsStore.getModelError}
          isPaused={modelsStore.isPaused}
          isBusy={modelsStore.isBusy}
          onModelQualityTierChange={handleModelQualityTierChange}
          onChangeFolder={handleChangeFolder}
          onImportModel={handleImportModel}
          onDownload={handleModelDownload}
          onPause={handleModelPause}
          onCancel={handleModelCancel}
          onDelete={handleModelDelete}
          onRevealLocation={handleModelRevealLocation}
          onSetDefault={handleModelSetDefault}
        />
      </Tabs.Content>

      <Tabs.Content value="about">
        <SettingsAboutTab />
      </Tabs.Content>
    </Tabs.Root>
  </div>
</main>
