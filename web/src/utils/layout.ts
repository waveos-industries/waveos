import type { Tab, View } from '../types';

export interface LayoutState {
  tabs: Tab[];
  active: string;
  split: boolean;
}

export const firstTab: Tab = { key: 'home', view: 'home', title: 'Visão geral' };

function isTaskTab(tab: Tab): boolean {
  return Boolean(tab.task);
}

export function isSessionTab(tab: Tab | undefined): boolean {
  return Boolean(tab && tab.task && tab.view === 'sessions');
}

export function shouldShowTabStrip(layout: LayoutState): boolean {
  return layout.tabs.length > 1 || layout.tabs.some(isTaskTab);
}

export function normalizeLayout(rawTabs: Tab[], activeKey: string | undefined): LayoutState {
  if (!rawTabs.length) {
    return { tabs: [firstTab], active: firstTab.key, split: false };
  }
  const seen = new Set<string>();
  const unique = rawTabs.filter(tab => {
    if (seen.has(tab.key)) return false;
    seen.add(tab.key);
    return true;
  });
  const activeTab = unique.find(tab => tab.key === activeKey);
  const keptNonTaskKey =
    activeTab && !isTaskTab(activeTab)
      ? activeTab.key
      : unique.filter(tab => !isTaskTab(tab)).at(-1)?.key;
  const tabs = unique.filter(tab => isTaskTab(tab) || tab.key === keptNonTaskKey);
  const safeTabs = tabs.length ? tabs : [firstTab];
  const active =
    activeKey && safeTabs.some(tab => tab.key === activeKey) ? activeKey : safeTabs[0].key;
  return { tabs: safeTabs, active, split: false };
}

export function navigateLayout(previous: LayoutState, view: View, title: string): LayoutState {
  const nextTab: Tab = { key: view, view, title };
  if (previous.tabs.some(item => item.key === view)) {
    return { ...previous, active: view };
  }
  const currentActive = previous.tabs.find(item => item.key === previous.active);
  const replaceIndex =
    currentActive && !isTaskTab(currentActive)
      ? previous.tabs.findIndex(item => item.key === currentActive.key)
      : previous.tabs.findIndex(item => !isTaskTab(item));
  const tabs =
    replaceIndex >= 0
      ? previous.tabs.map((item, index) => (index === replaceIndex ? nextTab : item))
      : [nextTab, ...previous.tabs];
  return { ...previous, active: view, tabs };
}

export function openTabInLayout(previous: LayoutState, tab: Tab): LayoutState {
  return {
    ...previous,
    active: tab.key,
    tabs: previous.tabs.some(item => item.key === tab.key)
      ? previous.tabs
      : [...previous.tabs, tab],
  };
}

export function closeTabInLayout(previous: LayoutState, key: string): LayoutState {
  const tabs = previous.tabs.filter(tab => tab.key !== key);
  return {
    ...previous,
    tabs: tabs.length ? tabs : [firstTab],
    active: previous.active === key ? (tabs.at(-1)?.key ?? firstTab.key) : previous.active,
    split: previous.split && tabs.length > 1,
  };
}
