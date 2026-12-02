import axios, { AxiosInstance, AxiosError } from 'axios';
import AsyncStorage from '@react-native-async-storage/async-storage';

const API_URL = process.env.EXPO_PUBLIC_API_URL || 'http://localhost:8000/api/v1';

/**
 * API client configuration with axios
 * Handles JWT token injection and error handling
 */
class ApiClient {
  private client: AxiosInstance;

  constructor() {
    this.client = axios.create({
      baseURL: API_URL,
      timeout: 10000,
      headers: {
        'Content-Type': 'application/json',
      },
    });

    // Add request interceptor to inject JWT token
    this.client.interceptors.request.use(
      async (config) => {
        try {
          const token = await AsyncStorage.getItem('authToken');
          if (token && config.headers) {
            config.headers.Authorization = `Bearer ${token}`;
          }
        } catch (error) {
          console.error('Failed to get auth token', error);
        }
        return config;
      },
      (error) => Promise.reject(error)
    );

    // Add response interceptor for error handling
    this.client.interceptors.response.use(
      (response) => response,
      (error: AxiosError) => {
        if (error.response?.status === 401) {
          // Token expired or invalid - clear storage
          AsyncStorage.removeItem('authToken');
          AsyncStorage.removeItem('authUser');
        }
        return Promise.reject(error);
      }
    );
  }

  /**
   * Login with email and password
   */
  async login(email: string, password: string) {
    return this.client.post('/auth/login', { email, password });
  }

  /**
   * Logout
   */
  async logout() {
    return this.client.post('/auth/logout');
  }

  /**
   * Refresh authentication token
   */
  async refreshToken() {
    return this.client.post('/auth/refresh');
  }

  /**
   * Get all facts
   */
  async getFacts(page = 1, limit = 20) {
    return this.client.get('/facts', { params: { page, limit } });
  }

  /**
   * Get single fact by ID
   */
  async getFactById(id: string) {
    return this.client.get(`/facts/${id}`);
  }

  /**
   * Create new fact
   */
  async createFact(data: any) {
    return this.client.post('/facts', data);
  }

  /**
   * Update fact
   */
  async updateFact(id: string, data: any) {
    return this.client.put(`/facts/${id}`, data);
  }

  /**
   * Delete fact
   */
  async deleteFact(id: string) {
    return this.client.delete(`/facts/${id}`);
  }

  /**
   * Advanced search
   */
  async search(query: string, filters: any = {}) {
    return this.client.post('/search/advanced', { query, filters });
  }

  /**
   * Get related facts
   */
  async getRelatedFacts(factId: string) {
    return this.client.get(`/facts/${factId}/related`);
  }

  /**
   * Add comment
   */
  async addComment(factId: string, text: string) {
    return this.client.post('/comments', { fact_id: factId, text });
  }

  /**
   * Get comments
   */
  async getComments(factId: string) {
    return this.client.get(`/facts/${factId}/comments`);
  }

  /**
   * Get analytics
   */
  async getAnalytics() {
    return this.client.get('/analytics');
  }

  /**
   * Health check
   */
  async healthCheck() {
    return this.client.get('/v2/health');
  }
}

export default new ApiClient();
