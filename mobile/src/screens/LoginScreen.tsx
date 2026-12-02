import React, { useState, useEffect } from 'react';
import {
  View,
  Text,
  TextInput,
  TouchableOpacity,
  StyleSheet,
  ScrollView,
  ActivityIndicator,
  Alert,
  KeyboardAvoidingView,
  Platform,
} from 'react-native';
import { useDispatch, useSelector } from 'react-redux';
import { loginSuccess, loginError } from '@redux/slices/authSlice';
import { RootState, AppDispatch } from '@redux/store';
import authService from '@services/authService';
import { validateLoginForm } from '@utils/validators';
import AsyncStorage from '@react-native-async-storage/async-storage';

/**
 * Login Screen Component
 * Handles user authentication with email/password and biometric option
 */
export function LoginScreen({ navigation }: any) {
  const dispatch = useDispatch<AppDispatch>();
  const auth = useSelector((state: RootState) => state.auth);

  const [email, setEmail] = useState('admin@abrial.dev');
  const [password, setPassword] = useState('admin123');
  const [loading, setLoading] = useState(false);
  const [errors, setErrors] = useState<Record<string, string>>({});
  const [showPassword, setShowPassword] = useState(false);
  const [biometricAvailable, setBiometricAvailable] = useState(false);
  const [biometricEnabled, setBiometricEnabled] = useState(false);

  // Check biometric availability on mount
  useEffect(() => {
    checkBiometricAvailability();
  }, []);

  const checkBiometricAvailability = async () => {
    try {
      const available = await authService.isBiometricAvailable();
      const enabled = await authService.isBiometricEnabled();
      setBiometricAvailable(available);
      setBiometricEnabled(enabled);

      if (enabled) {
        const bioEmail = await authService.getBiometricEmail();
        if (bioEmail) {
          setEmail(bioEmail);
        }
      }
    } catch (error) {
      console.error('Biometric check error', error);
    }
  };

  /**
   * Handle email/password login
   */
  const handleLogin = async () => {
    // Validate form
    const validationErrors = validateLoginForm(email, password);
    if (validationErrors.length > 0) {
      const errorMap: Record<string, string> = {};
      validationErrors.forEach((err) => {
        errorMap[err.field] = err.message;
      });
      setErrors(errorMap);
      return;
    }

    setLoading(true);
    setErrors({});

    try {
      const { user, token } = await authService.login(email, password);
      dispatch(loginSuccess({ user, token }));
    } catch (error: any) {
      const message = error.message || 'Login failed';
      setErrors({ submit: message });
      dispatch(loginError(message));
      Alert.alert('Login Error', message);
    } finally {
      setLoading(false);
    }
  };

  /**
   * Handle biometric login
   */
  const handleBiometricLogin = async () => {
    if (!biometricEnabled) {
      Alert.alert('Biometric Login', 'Please enable biometric login in settings first');
      return;
    }

    setLoading(true);
    try {
      const result = await authService.loginWithBiometric(password);
      if (result) {
        dispatch(loginSuccess(result));
      } else {
        Alert.alert('Biometric Login Failed', 'Biometric authentication was cancelled');
      }
    } catch (error: any) {
      const message = error.message || 'Biometric login failed';
      Alert.alert('Login Error', message);
    } finally {
      setLoading(false);
    }
  };

  /**
   * Handle enable biometric
   */
  const handleEnableBiometric = async () => {
    try {
      await authService.enableBiometric(email);
      setBiometricEnabled(true);
      Alert.alert('Success', 'Biometric authentication enabled');
    } catch (error: any) {
      Alert.alert('Error', error.message);
    }
  };

  return (
    <KeyboardAvoidingView
      behavior={Platform.OS === 'ios' ? 'padding' : 'height'}
      style={styles.container}
    >
      <ScrollView
        contentContainerStyle={styles.scrollContent}
        showsVerticalScrollIndicator={false}
      >
        {/* Header */}
        <View style={styles.header}>
          <Text style={styles.title}>🚀 Abrial</Text>
          <Text style={styles.subtitle}>Semantic Knowledge Engine</Text>
        </View>

        {/* Error message */}
        {errors.submit && (
          <View style={styles.errorContainer}>
            <Text style={styles.errorText}>{errors.submit}</Text>
          </View>
        )}

        {/* Email input */}
        <View style={styles.inputGroup}>
          <Text style={styles.label}>Email</Text>
          <TextInput
            style={[styles.input, errors.email && styles.inputError]}
            placeholder="admin@abrial.dev"
            value={email}
            onChangeText={(text) => {
              setEmail(text);
              setErrors({ ...errors, email: '' });
            }}
            editable={!loading}
            keyboardType="email-address"
            autoCapitalize="none"
            placeholderTextColor="#999"
          />
          {errors.email && <Text style={styles.fieldError}>{errors.email}</Text>}
        </View>

        {/* Password input */}
        <View style={styles.inputGroup}>
          <View style={styles.labelRow}>
            <Text style={styles.label}>Password</Text>
            <TouchableOpacity onPress={() => setShowPassword(!showPassword)}>
              <Text style={styles.togglePassword}>{showPassword ? '👁 Hide' : '👁️‍🗨 Show'}</Text>
            </TouchableOpacity>
          </View>
          <TextInput
            style={[styles.input, errors.password && styles.inputError]}
            placeholder="Enter your password"
            value={password}
            onChangeText={(text) => {
              setPassword(text);
              setErrors({ ...errors, password: '' });
            }}
            editable={!loading}
            secureTextEntry={!showPassword}
            placeholderTextColor="#999"
          />
          {errors.password && <Text style={styles.fieldError}>{errors.password}</Text>}
        </View>

        {/* Login button */}
        <TouchableOpacity
          style={[styles.button, styles.loginButton, loading && styles.buttonDisabled]}
          onPress={handleLogin}
          disabled={loading}
        >
          {loading ? (
            <ActivityIndicator color="#fff" />
          ) : (
            <Text style={styles.buttonText}>🔓 Login</Text>
          )}
        </TouchableOpacity>

        {/* Divider */}
        {biometricAvailable && (
          <>
            <View style={styles.divider}>
              <View style={styles.dividerLine} />
              <Text style={styles.dividerText}>OR</Text>
              <View style={styles.dividerLine} />
            </View>

            {/* Biometric button */}
            {biometricEnabled ? (
              <TouchableOpacity
                style={[styles.button, styles.biometricButton]}
                onPress={handleBiometricLogin}
                disabled={loading}
              >
                <Text style={styles.buttonText}>👆 Login with Biometric</Text>
              </TouchableOpacity>
            ) : (
              <TouchableOpacity
                style={[styles.button, styles.biometricButton]}
                onPress={handleEnableBiometric}
              >
                <Text style={styles.buttonText}>✓ Enable Biometric Login</Text>
              </TouchableOpacity>
            )}
          </>
        )}

        {/* Test users info */}
        <View style={styles.testUsersContainer}>
          <Text style={styles.testUsersTitle}>Test Users:</Text>
          <Text style={styles.testUser}>👤 admin@abrial.dev / admin123</Text>
          <Text style={styles.testUser}>👤 editor@abrial.dev / editor123</Text>
          <Text style={styles.testUser}>👤 viewer@abrial.dev / viewer123</Text>
        </View>

        {/* Footer */}
        <View style={styles.footer}>
          <Text style={styles.footerText}>Phase 5.1 Mobile App</Text>
          <Text style={styles.versionText}>v0.1.0</Text>
        </View>
      </ScrollView>
    </KeyboardAvoidingView>
  );
}

const styles = StyleSheet.create({
  container: {
    flex: 1,
    backgroundColor: '#f5f5f5',
  },
  scrollContent: {
    flexGrow: 1,
    padding: 24,
    justifyContent: 'center',
  },
  header: {
    alignItems: 'center',
    marginBottom: 32,
  },
  title: {
    fontSize: 48,
    fontWeight: 'bold',
    color: '#667eea',
    marginBottom: 8,
  },
  subtitle: {
    fontSize: 16,
    color: '#666',
    textAlign: 'center',
  },
  errorContainer: {
    backgroundColor: '#fee',
    borderLeftWidth: 4,
    borderLeftColor: '#f44',
    padding: 12,
    borderRadius: 8,
    marginBottom: 16,
  },
  errorText: {
    color: '#c33',
    fontSize: 14,
    fontWeight: '500',
  },
  inputGroup: {
    marginBottom: 16,
  },
  labelRow: {
    flexDirection: 'row',
    justifyContent: 'space-between',
    alignItems: 'center',
    marginBottom: 8,
  },
  label: {
    fontSize: 14,
    fontWeight: '600',
    color: '#333',
  },
  togglePassword: {
    fontSize: 12,
    color: '#667eea',
  },
  input: {
    backgroundColor: '#fff',
    borderWidth: 1,
    borderColor: '#ddd',
    borderRadius: 8,
    paddingHorizontal: 16,
    paddingVertical: 12,
    fontSize: 16,
    color: '#333',
  },
  inputError: {
    borderColor: '#f44',
    backgroundColor: '#fff9f9',
  },
  fieldError: {
    color: '#f44',
    fontSize: 12,
    marginTop: 4,
  },
  button: {
    paddingVertical: 14,
    borderRadius: 8,
    alignItems: 'center',
    justifyContent: 'center',
    marginTop: 8,
  },
  loginButton: {
    backgroundColor: '#667eea',
  },
  biometricButton: {
    backgroundColor: '#764ba2',
  },
  buttonText: {
    fontSize: 16,
    fontWeight: '600',
    color: '#fff',
  },
  buttonDisabled: {
    opacity: 0.5,
  },
  divider: {
    flexDirection: 'row',
    alignItems: 'center',
    marginVertical: 24,
  },
  dividerLine: {
    flex: 1,
    height: 1,
    backgroundColor: '#ddd',
  },
  dividerText: {
    marginHorizontal: 12,
    color: '#999',
    fontSize: 12,
  },
  testUsersContainer: {
    backgroundColor: '#f0f4ff',
    borderRadius: 8,
    padding: 12,
    marginVertical: 24,
    borderLeftWidth: 3,
    borderLeftColor: '#667eea',
  },
  testUsersTitle: {
    fontSize: 12,
    fontWeight: '600',
    color: '#333',
    marginBottom: 8,
  },
  testUser: {
    fontSize: 12,
    color: '#666',
    marginBottom: 4,
  },
  footer: {
    alignItems: 'center',
    marginTop: 32,
  },
  footerText: {
    fontSize: 12,
    color: '#999',
  },
  versionText: {
    fontSize: 11,
    color: '#bbb',
    marginTop: 4,
  },
});

export default LoginScreen;
