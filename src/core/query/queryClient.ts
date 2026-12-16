import { QueryClient } from '@tanstack/react-query';

let sharedQueryClient: QueryClient | null = null;

export function getAppQueryClient(): QueryClient {
  if (!sharedQueryClient) {
    sharedQueryClient = new QueryClient({
      defaultOptions: {
        queries: {
          networkMode: 'always',
          staleTime: 1000 * 60 * 5, // 5 minutes for local desktop scans
          gcTime: 1000 * 60 * 60 * 24, // 24 hours in-memory retention
          retry: 1,
          refetchOnWindowFocus: false,
          refetchOnReconnect: false,
        },
        mutations: {
          networkMode: 'always',
        },
      },
    });
  }
  return sharedQueryClient;
}
